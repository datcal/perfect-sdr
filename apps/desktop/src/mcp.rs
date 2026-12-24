// SPDX-License-Identifier: MPL-2.0

//! Lets assistants such as Claude use the app through the Model Context Protocol.
//!
//! Off until it is switched on in the settings. It listens only on this computer, and refuses requests that a web
//! page in a browser could send. What the tools do is in [`crate::commands`].

use std::io::Write;
use std::net::{Ipv4Addr, TcpListener};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use perfect_sdr_engine::Recording;
use rmcp::model::*;
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::commands::{Arguments, Outcome, TOOLS};

/// 73 are the best regards in Morse code.
pub const PORT: u16 = 7373;
pub const ADDRESS: &str = "http://127.0.0.1:7373/mcp";

/// Something to be done by the window, which answers through `reply`.
pub struct Request {
    pub tool: String,
    pub arguments: Arguments,
    pub reply: oneshot::Sender<Result<Outcome, String>>,
}

pub type Requests = mpsc::UnboundedSender<Request>;

pub fn requests() -> (Requests, mpsc::UnboundedReceiver<Request>) {
    mpsc::unbounded_channel()
}

/// Runs until dropped.
pub struct Server {
    _stop: oneshot::Sender<()>,
}

impl Server {
    pub fn start(port: u16, requests: Requests) -> Result<Self, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let (stop, stopped) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        std::thread::Builder::new()
            .name("mcp".into())
            .spawn(move || {
                runtime.block_on(async {
                    tokio::select! {
                        _ = stopped => {}
                        result = serve(listener, requests) => {
                            if let Err(e) = result {
                                eprintln!("mcp: {e}");
                            }
                        }
                    }
                });
                // A picture that never comes must not keep the thread.
                runtime.shutdown_background();
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { _stop: stop })
    }
}

async fn serve(listener: TcpListener, requests: Requests) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::from_std(listener)?;
    // The default accepts only local names as host. No web page has a reason to connect, so all are refused.
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .enforce_origin_validation();
    let service = StreamableHttpService::new(
        move || {
            Ok(Handler {
                requests: requests.clone(),
            })
        },
        Arc::new(LocalSessionManager::default()),
        config,
    );
    loop {
        let (stream, _) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let service = TowerToHyperService::new(service.clone());
        tokio::spawn(async move {
            // Fails when the other side goes away, which is not worth a word.
            let _ = hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await;
        });
    }
}

#[derive(Clone)]
struct Handler {
    requests: Requests,
}

impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "perfect-sdr",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(
                "Controls the running Perfect SDR app, a receiver for ham radio. Start with state. Frequencies are \
                 in Hz. The person sees every change at once and may use the app at the same time. Nothing can be \
                 transmitted yet.",
            )
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let result = match self.ask(request).await {
            Ok(content) => CallToolResult::success(content),
            Err(reason) => CallToolResult::error(vec![ContentBlock::text(reason)]),
        };
        Ok(result.into())
    }
}

impl Handler {
    async fn ask(&self, request: CallToolRequestParams) -> Result<Vec<ContentBlock>, String> {
        let closed = "The app is closing";
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request {
                tool: request.name.into_owned(),
                arguments: request.arguments.unwrap_or_default(),
                reply,
            })
            .map_err(|_| closed)?;
        match answer.await.map_err(|_| closed)?? {
            Outcome::Done(value) => Ok(vec![ContentBlock::text(value.to_string())]),
            Outcome::Sound {
                mut recording,
                seconds,
                save,
            } => {
                let limit = tokio::time::Instant::now() + Duration::from_secs_f32(seconds + 3.0);
                let sound = loop {
                    if let Some(sound) = recording.take() {
                        break sound;
                    }
                    if tokio::time::Instant::now() > limit {
                        return Err("The sound card takes no sound".into());
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                };
                let mut result = measure(&sound);
                result["seconds"] = json!(sound.len() as f32 / recording.rate as f32);
                if save {
                    let path = write_wav(&sound, &recording).map_err(|e| e.to_string())?;
                    result["file"] = json!(path);
                }
                Ok(vec![ContentBlock::text(result.to_string())])
            }
            #[cfg(target_os = "linux")]
            Outcome::Picture { picture, size } => {
                let png = tokio::task::spawn_blocking(move || {
                    let picture = picture
                        .recv_timeout(Duration::from_secs(4))
                        .map_err(|_| "The window draws nothing; it is probably hidden")??;
                    encode(picture, size)
                })
                .await
                .map_err(|e| e.to_string())??;
                let text = base64::engine::general_purpose::STANDARD.encode(png);
                Ok(vec![ContentBlock::image(text, "image/png")])
            }
        }
    }
}

fn tools() -> Vec<Tool> {
    TOOLS
        .iter()
        .map(|tool| {
            let properties: Arguments = tool
                .arguments
                .iter()
                .map(|(name, kind, about)| {
                    (
                        name.to_string(),
                        json!({"type": kind, "description": about}),
                    )
                })
                .collect();
            let mut schema = Arguments::new();
            schema.insert("type".into(), "object".into());
            schema.insert("properties".into(), Value::Object(properties));
            schema.insert("additionalProperties".into(), false.into());
            Tool::new(tool.name, tool.about, Arc::new(schema))
                .with_annotations(ToolAnnotations::new().read_only(tool.reads_only))
        })
        .collect()
}

/// Level of both sides and how alike they are.
fn measure(sound: &[[f32; 2]]) -> Value {
    let count = sound.len().max(1) as f64;
    let sum = |f: &dyn Fn(&[f32; 2]) -> f64| sound.iter().map(f).sum::<f64>();
    let db = |x: f64| (x > 0.0).then(|| (x.log10() * 200.0).round() / 10.0);
    let power = [0, 1].map(|i| sum(&|s| (s[i] as f64).powi(2)));
    let side = |i: usize| {
        let peak = sound.iter().fold(0.0, |p: f64, s| p.max(s[i].abs() as f64));
        json!({
            "level_dbfs": db((power[i] / count).sqrt()),
            "peak_dbfs": db(peak),
            "silent": peak == 0.0,
        })
    };
    let both = sum(&|s| s[0] as f64 * s[1] as f64);
    let alike = (power[0] > 0.0 && power[1] > 0.0)
        .then(|| (both / (power[0] * power[1]).sqrt() * 1000.0).round() / 1000.0);
    json!({"left": side(0), "right": side(1), "alike": alike})
}

/// The music folder of the desktop, in which the recordings get a folder of their own.
fn music_folder() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    let named = std::fs::read_to_string(home.join(".config/user-dirs.dirs"))
        .ok()
        .and_then(|text| {
            let line = text
                .lines()
                .find_map(|l| l.strip_prefix("XDG_MUSIC_DIR="))?;
            Some(PathBuf::from(
                line.trim_matches('"')
                    .replace("$HOME", &home.to_string_lossy()),
            ))
        });
    Some(
        named
            .unwrap_or_else(|| home.join("Music"))
            .join("Perfect SDR"),
    )
}

fn write_wav(sound: &[[f32; 2]], recording: &Recording) -> std::io::Result<PathBuf> {
    let folder = music_folder().ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{:.0}.wav", crate::station::now()));
    let mut file = std::io::BufWriter::new(std::fs::File::create_new(&path)?);
    file.write_all(&wav(sound, recording.rate))?;
    file.flush()?;
    Ok(path)
}

fn wav(sound: &[[f32; 2]], rate: u32) -> Vec<u8> {
    let length = sound.len() as u32 * 4;
    let mut bytes = Vec::with_capacity(44 + length as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + length).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * 4).to_le_bytes());
    bytes.extend(4u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(length.to_le_bytes());
    for sample in sound.iter().flatten() {
        bytes.extend(((sample * 32767.0).round() as i16).to_le_bytes());
    }
    bytes
}

/// A PNG file in the size of the window, so that positions in it can be clicked.
#[cfg(target_os = "linux")]
fn encode(picture: gpui_renderer_wgpu::Picture, size: (u32, u32)) -> Result<Vec<u8>, String> {
    let mut image = image::RgbaImage::from_raw(picture.width, picture.height, picture.rgba)
        .ok_or("The picture is damaged")?;
    if image.dimensions() != size {
        image = image::imageops::thumbnail(&image, size.0, size.1);
    }
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::from(image)
        .to_rgb8()
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(png.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_both_sides() {
        let left: Vec<[f32; 2]> = (0..100).map(|i| [(i as f32).sin(), 0.0]).collect();
        let result = measure(&left);
        assert_eq!(result["right"]["silent"], true);
        assert_eq!(result["right"]["level_dbfs"], Value::Null);
        assert_eq!(result["left"]["silent"], false);
        let both: Vec<[f32; 2]> = left.iter().map(|s| [s[0], s[0]]).collect();
        assert_eq!(measure(&both)["alike"], 1.0);
        assert_eq!(measure(&[])["left"]["silent"], true);
    }

    #[test]
    fn writes_wav_files() {
        let bytes = wav(&[[0.0, 1.0], [-1.0, 0.5]], 48_000);
        assert_eq!(bytes.len(), 44 + 8);
        assert_eq!(&bytes[40..44], &8u32.to_le_bytes());
        assert_eq!(&bytes[46..48], &32767i16.to_le_bytes());
    }
}

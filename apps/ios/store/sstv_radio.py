# SPDX-License-Identifier: MPL-2.0
"""A made-up network radio (rtl_tcp) on 127.0.0.1:PORT that sends an SSTV picture (PD120) on 145.800 MHz, narrow FM.

For store pictures and tests: the app really decodes it. Needs: pip install pysstv numpy pillow
    python sstv_radio.py [PORT]             serve, over and over, with a pause of 4 s
    python sstv_radio.py --wav FILE         only write the sound
    python sstv_radio.py --card FILE FONT   only draw the test card
The picture is card.png beside this file, 640x496.
"""
import socket
import struct
import sys
import time
import wave
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

SOUND, STATION, SWING = 24000, 145_800_000, 3000
HERE = Path(__file__).parent


def card(path, font):
    """Made without photos, so that nobody else has rights to it."""
    w, h = 640, 496
    y, x = np.mgrid[0:h, 0:w].astype(float)
    sky = np.clip((y / h)[..., None] * np.array([70, 120, 190]) + [6, 10, 40], 0, 255)
    distance = np.hypot(x - 320, y - 1010)
    glow = np.exp(-np.clip(distance - 660, 0, None) / 26)[..., None] * np.array([90, 170, 255])
    picture = np.where((distance < 660)[..., None], [22, 82, 150], np.clip(sky * .6 + glow, 0, 255))
    waves = np.sin(x / 47) + np.sin(y / 23 + x / 90) + np.sin((x + y) / 71)
    picture = np.where(((distance < 655) & (waves > .9))[..., None], [58, 128, 72], picture)
    image = Image.fromarray(picture.astype(np.uint8))
    d = ImageDraw.Draw(image)
    for i, c in enumerate(("#ffffff", "#f2d13c", "#35c4d0", "#46b35a", "#c44fb0", "#d63d33", "#3056c8", "#111111")):
        d.rectangle((i * 80, 0, i * 80 + 79, 58), fill=c)
    big, small = ImageFont.truetype(font, 92), ImageFont.truetype(font, 40)
    d.text((320, 150), "CQ SSTV", font=big, anchor="mm", fill="white")
    d.text((320, 235), "N0CALL  IO91", font=small, anchor="mm", fill="#f2d13c")
    d.text((320, 440), "PD120 test card", font=small, anchor="mm", fill="white")
    image.save(path)


def sound():
    from pysstv.color import PD120
    tones = PD120(Image.open(HERE / "card.png").convert("RGB"), SOUND, 16)
    return np.fromiter(tones.gen_samples(), np.int16).astype(np.float32) / 32768


def serve(port):
    audio = np.concatenate([sound(), np.zeros(4 * SOUND, np.float32)])
    turns = np.concatenate([[0], np.cumsum(audio, dtype=np.float64)]) * SWING / SOUND  # phase in turns
    random = np.random.default_rng(1)
    noise = (random.normal(0, 1.2, (1 << 20, 2)) + 127.5).astype(np.float32)
    server = socket.socket()
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", port))
    server.listen(1)
    print("ready", flush=True)
    while True:
        client, _ = server.accept()
        rate, center, sent, begin, waiting = 2_400_000, STATION, 0.0, time.monotonic(), b""
        carrier = 0.0
        try:
            client.sendall(b"RTL0" + struct.pack(">II", 5, 29))
            while True:
                client.setblocking(False)
                try:
                    got = client.recv(4096)
                    if not got:
                        break
                    waiting += got
                except BlockingIOError:
                    pass
                client.setblocking(True)
                while len(waiting) >= 5:
                    command, value = struct.unpack(">BI", waiting[:5])
                    waiting = waiting[5:]
                    if command == 1:
                        center = value
                    elif command == 2 and value:
                        rate = value
                count = rate // 20
                t = sent + np.arange(count) / rate
                at = (t * SOUND) % len(audio)
                whole = at.astype(np.int64)
                phase = turns[whole] + (turns[whole + 1] - turns[whole]) * (at - whole)
                offset = STATION - center
                phase += carrier + offset * np.arange(count) / rate
                carrier = (carrier + offset * count / rate) % 1
                level = 40 if abs(offset) < rate / 2 else 0
                start = int(random.integers(0, len(noise) - count)) if count < len(noise) else 0
                iq = noise[start:start + count].copy()
                angle = (2 * np.pi * phase).astype(np.float32)
                iq[:, 0] += level * np.cos(angle)
                iq[:, 1] += level * np.sin(angle)
                client.sendall(np.clip(iq, 0, 255).astype(np.uint8).tobytes())
                sent += count / rate
                time.sleep(max(0, begin + sent - time.monotonic()))
        except OSError:
            pass
        client.close()


if __name__ == "__main__":
    if sys.argv[1:2] == ["--card"]:
        card(*sys.argv[2:4])
    elif sys.argv[1:2] == ["--wav"]:
        with wave.open(sys.argv[2], "wb") as f:
            f.setparams((1, 2, SOUND, 0, "NONE", ""))
            f.writeframes((sound() * 32767).astype(np.int16).tobytes())
    else:
        serve(int(sys.argv[1]) if len(sys.argv) > 1 else 14550)

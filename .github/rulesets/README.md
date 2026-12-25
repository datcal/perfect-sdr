# Rules for the main branch

GitHub does not read `main.json` by itself. A repository admin applies it once, from the root of the repository:

```bash
gh api -X POST repos/{owner}/{repo}/rulesets --input .github/rulesets/main.json
```

To change a rule later, edit the file and send it with `-X PUT` to `repos/{owner}/{repo}/rulesets/ID`;
`gh api repos/{owner}/{repo}/rulesets` lists the id.

- Changes need a pull request, an approval of a code owner, resolved threads, signed commits and green CI.
- `main` cannot be deleted or force-pushed.
- Owners of the organization can bypass all of this.

The required checks are job names in `.github/workflows/ci.yml` and `commits.yml`. Change both together,
and `release-pr.yml`, which reports them for the pull request of the release bot.

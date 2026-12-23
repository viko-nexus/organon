# Demo video

A 48-second, 1920×1080 film that introduces Organon:
[organon-demo.mp4](../organon-demo.mp4), with a GIF preview in
[organon-demo.gif](../organon-demo.gif). It has no sound.

| Time | Scene | File |
|---|---|---|
| 0–13 s | Five agents in one folder, then each in its own git worktree | [compositions/order.html](compositions/order.html) |
| 13–32 s | Agents, provider fallback, quota, skills, memory, automations | [compositions/features.html](compositions/features.html) |
| 32–40 s | The move from the Node host to the Rust host, in numbers | [compositions/engine.html](compositions/engine.html) |
| 40–48 s | The lyre mark, the name and the repository link | [compositions/finale.html](compositions/finale.html) |

The numbers in the engine scene were counted on `main` on 2026-12-24: lines in `app-rs/**/*.rs`,
merged pull requests (`gh pr list --state merged`), commits not on `upstream`, and decisions in
[decisions.md](../../product/decisions.md). The icons and the mark are the ones in
[docs/brand](../../brand/README.md). On-screen text is in Indonesian.

## Render it again

```sh
cd docs/media/demo-video
npx hyperframes check
npx hyperframes render -o ../organon-demo.mp4 --crf 23
```

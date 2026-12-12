# Brand

Organon's mark is a **lyre**. *Organon* is Greek for "instrument, tool"
([naming.md](../product/naming.md)), and the lyre is the classic Greek instrument. Chosen by the
owner on 2026-11-18 out of five drafts (decision D-12 in [decisions.md](../product/decisions.md)).

The mark is one colour with no gradient, so the same drawing works as an app icon, a favicon and a
rubber stamp.

## Files

| File | Use |
|---|---|
| [organon-mark.svg](organon-mark.svg) | The mark. Use it at 48 px and up. |
| [organon-mark-small.svg](organon-mark-small.svg) | 32 px and below: thicker lines, two strings instead of three, because three strings blur into grey at that size. |
| [app-icon.svg](app-icon.svg) | macOS app icon source, 1024 × 1024 on Apple's 824 px rounded square. |
| [app-icon-small.svg](app-icon-small.svg) | The same icon drawn with the small mark, for the 16 and 32 px icon sizes. |
| [organon.icns](organon.icns) | macOS icon built from the two app icon sources (16 to 1024 px). |
| [organon-stamp.svg](organon-stamp.svg) | Round stamp with "ORGANON • ΟΡΓΑΝΟΝ" around the mark. |
| [png/](png/) | Renders for previews: the mark at 512 px, the app icon at 1024 px, the stamp at 400 px. |

## Colours

| Name | Hex | Use |
|---|---|---|
| Ink | `#16181D` | The mark, and the app icon background |
| Paper | `#FFFFFF` | The mark on the app icon |
| Stamp red | `#B42318` | The stamp |

## Rules

- One colour at a time. No gradient, shadow or outline effect.
- Keep clear space around the mark of at least a quarter of its width.
- At 16 px the strings merge; the shape (bowl and horns) still reads. If a sharper favicon is needed,
  draw a 16 px version with one string instead of scaling this one down.
- The stamp text is set in [Cinzel](https://fonts.google.com/specimen/Cinzel) with
  [GFS Didot](https://fonts.google.com/specimen/GFS+Didot) for the Greek letters (both SIL Open Font
  License). Convert the text to outlines, or send a high resolution PNG, before it goes to a stamp
  maker; the PNG in `png/` was rendered without Cinzel installed.

## Rebuilding the icon

`organon.icns` is generated from the SVG sources with `rsvg-convert` (librsvg) and `iconutil`
(macOS). Sizes of 32 px and below use `app-icon-small.svg`.

```bash
cd docs/brand
mkdir -p organon.iconset
for s in 16 32 128 256 512; do
  src=app-icon.svg; [ $s -le 32 ] && src=app-icon-small.svg
  rsvg-convert -w $s -h $s $src -o organon.iconset/icon_${s}x${s}.png
  d=$((s*2)); src2=app-icon.svg; [ $d -le 32 ] && src2=app-icon-small.svg
  rsvg-convert -w $d -h $d $src2 -o organon.iconset/icon_${s}x${s}@2x.png
done
iconutil -c icns organon.iconset -o organon.icns
rm -r organon.iconset
```

`rsvg-convert` does not draw text on a path, so render the stamp in a browser or with Quick Look
(`qlmanage -t -s 400 -o png organon-stamp.svg`).

## Icons (approved 2026-12-12)

A first set of Greek-symbol interface icons for the settings pages of
[phase 19](../plan/phase-19-openbot-agents-and-fallback.md), drawn for D-92. They follow the mark:
one colour (`currentColor`), no fill, round line ends, on a 24 px grid with a 1.75 stroke, so they sit
beside the Lucide utility icons the app already uses. Approved by the owner on 2026-12-12. In the
app they are `GreekIcon` (`app/apps/desktop/src/renderer/components/icons/GreekIcon`), whose paths
are generated from these files and kept equal by its test.

| File | Meaning | Motif |
|---|---|---|
| [providers.svg](icons/providers.svg) | Providers | Amphora |
| [agents.svg](icons/agents.svg) | Agents | Corinthian helmet |
| [memory.svg](icons/memory.svg) | Memory | Scroll |
| [skills.svg](icons/skills.svg) | Skills | Laurel wreath |
| [model.svg](icons/model.svg) | Model (Brain) | Owl of Athena |
| [backup-models.svg](icons/backup-models.svg) | Backup models | Meander arrows |
| [instructions.svg](icons/instructions.svg) | Instructions | Stele |
| [permissions.svg](icons/permissions.svg) | Permissions | Aspis shield |
| [advanced.svg](icons/advanced.svg) | Advanced, settings | Ionic column |
| [usage.svg](icons/usage.svg) | Usage | Hourglass |
| [routines.svg](icons/routines.svg) | Routines | Sundial |
| [apps.svg](icons/apps.svg) | Apps | Temple |
| [notify.svg](icons/notify.svg) | Notify | Salpinx (herald trumpet) |
| [custom-provider.svg](icons/custom-provider.svg) | Custom provider | Anvil of Hephaestus |
| [api-key.svg](icons/api-key.svg) | API key | Key with a meander bow |
| [marketplace.svg](icons/marketplace.svg) | Marketplace | Stoa |
| [files.svg](icons/files.svg) | Files | Pithos (storage jar) |

[icons/preview.png](icons/preview.png) shows each icon at 24 px and enlarged. Plain utility glyphs
(chevrons, plus, trash, close, search, pencil) stay Lucide, and provider logos stay their brands'.

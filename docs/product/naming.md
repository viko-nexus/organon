# Naming

## Chosen: Organon

*Organon* (Greek, "instrument, tool") is the name given to Aristotle's collected works on logic
([SEP: Aristotle's Logic](https://plato.stanford.edu/entries/aristotle-logic/)). Organon is our
instrument for running many agents: it does not think for us, it organises the work.

Chosen by the owner on 2026-11-17. It replaces the upstream product names everywhere a user or the OS
sees a name (decision [D-10](decisions.md#d-10--2026-11-17--rename-what-users-and-the-os-see-keep-internal-names)).

Suggested identifiers for phase 1:

| Item | Value |
|---|---|
| Product name | Organon |
| CLI command | `organon` |
| App id (macOS bundle id) | `com.vikonexus.organon` |
| URL protocol | `organon://` |
| Home directory | `~/.organon` |

## Collision check (2026-11-17)

- **npm:** no package named `organon`.
- **GitHub:** a small OpenOffice tool ([XRoemer/Organon](https://github.com/XRoemer/Organon)),
  different field. Two orgs named "Organon AI" exist with no public repos
  ([organonai](https://github.com/organonai), [Organon-AI](https://github.com/Organon-AI)).
  GitHub accounts `organon` and `organon-hq` are also taken.
- **Company:** Organon & Co. is "a global health care company"
  ([organon.com](https://www.organon.com/)).

Fine for private use. Before any public release, pick another name: the health care company and the
"Organon AI" orgs make it a trademark and search risk.

## Names considered

Checked against npm and GitHub on 2026-11-17.

| Name | Origin | Result |
|---|---|---|
| Kallipolis | Plato's ideal city, where each class does its own work ([SEP](https://plato.stanford.edu/entries/plato-ethics-politics/)) | Clean; long |
| Fadila | Al-Farabi's *al-Madina al-Fadila*, "the Perfect State" ([SEP](https://plato.stanford.edu/entries/al-farabi/)) | Clean; also a common given name |
| Tadbir | Ibn Bajja's *Tadbir al-Mutawahhid*, "Rule of the Solitary" ([SEP](https://plato.stanford.edu/entries/ibn-bajja/)) | Clean |
| Shura, Mizan | Islamic terms (consultation, balance) | Clean |
| Synodos, Hetairoi | Greek ("walking together", "companions") | Clean; Hetairoi hard to spell |
| RoleCall, AgentRoster, PitAgent | English | Clean |
| Kemudi | Indonesian ("helm") | Clean |
| Telos, Episteme, Phronesis, Ergon, Mantiq, Burhan, Majlis, AgentCrew, Agentry, ShipFlow | – | Rejected: already used by AI or agent tools |

# Selling Organon: plan

Proposed 2026-11-24, not started. This is a plan of its own, separate from
[phase-10-openbot-ideas.md](phase-10-openbot-ideas.md). Selling is not decided yet: until the owner says go,
AGENTS.md's rule that Organon is "for our own use only and is never sold or distributed" stays. The
owner's choices so far are recorded in [D-63](../product/decisions.md).

- [x] Buyers, what is sold and the privacy promise decided (D-63, 2026-11-24).
- [x] Where the product will live: a new repo and brand once Organon is stable (2026-11-24).
- [ ] The go decision, and everything under "Before the first sale".

**Where the product will live (owner, 2026-11-24).** This repo stays for research and testing until
Organon is stable and its features are done. The product is then made in a new repo, under an
organisation of its own, with a brand name that is not yet in use. The name is chosen after the
features are done. Moving to the new repo carries the MIT notice of the upstream app and every
third-party notice along (hard rule 3), and renames the app id, URL protocol and home folder again,
with a way to bring the owner's data across.

**Current disposition:** deferred. Organon remains personal and is not distributed.
The separate Organon Next app assumed below was replaced by the [in-place Rust host](phase-13-rust-host-cleanup.md).
Before reconsidering distribution, revisit the sign-in plan and review [OpenBot licensing under D-92](../product/decisions.md#d-92--2026-12-12--openbot-code-and-prompts-may-be-copied-settings-follow-openbot).

## The owner's choices (2026-11-24)

- **Buyers:** developers, worldwide.
- **What is sold:** the application, not AI. Buyers use their own AI accounts or keys; Organon
  resells no model access.
- **Privacy:** Organon does not record chats or AI output, and nothing is used for training or any
  other purpose. A buyer's work stays on the buyer's machines.

## What others charge for

| App | Free | Paid |
|---|---|---|
| Paradev (upstream) | The local app | "Pro" features: automations, mobile app, remote access, Slack, tasks, team collaboration. The "Get Organon Pro" dialog and its previews are still in our code ([FeaturePreview](https://github.com/viko-nexus/organon/tree/3bd8b4030/app/packages/ui/src/components/ProFeaturesDialog/components/FeaturePreview/components)). Billing ran on Autumn over Stripe (`app/.agents/skills/autumn`). |
| OpenBot | Noncommercial use | A commercial licence, Starter (1 user) or Team (2–10 users), bought in Settings › Billing ([README L728-L732](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/README.md#L728-L732)), and hosted servers that run while the user's computer is off ([hosted-servers.md](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/docs/hosted-servers.md)). |

So both charge for features that are switched on by payment and for servers they run. OpenBot also
charges for commercial use of the app itself.

## Proposed model

1. **Free:** the local app for one developer, with the core features. It works out of the box
   with a free agent (OpenCode's free models, see the note under item 6 of
   [phase-10-openbot-ideas.md](phase-10-openbot-ideas.md)), so a developer can try it without any AI account.
2. **Pro (paid, monthly or yearly):** features unlocked by a licence. Candidates, to decide later:
   the workflow canvas, chat bots, several servers, team use. Automations and remote access, which
   were Pro in Paradev, are already free in Organon.
3. **Later, hosted servers (paid):** our servers that keep a buyer's agents running when the
   computer is off (item 4 of phase-10-openbot-ideas.md). Only after self-hosted servers work, because they
   cost us money to run.

## Privacy promise

- Chats, prompts, files and AI output never leave the buyer's machines for our servers.
- The licence check sends only the licence key and a device id. It works offline for a while, so a
  lost connection does not lock the app.
- No product analytics that carry content. If analytics are ever added, they are opt-in and
  content-free.
- A written privacy policy says this before the first sale.

## Payments

- **Stripe directly does not fit an Indonesian company.** Stripe in Indonesia is a preview,
  invite-only programme; accounts take IDR only and process no cross-border transactions, and Stripe
  advises opening an account in another country for international payments
  ([Indonesia FAQ](https://support.stripe.com/questions/indonesia-faq),
  [global availability](https://stripe.com/global)).
- **Use a Merchant of Record (MoR).** The MoR sells on our behalf, handles sales tax and VAT in each
  country, and pays out to us.
  - Polar lists Indonesia among its payout countries
    ([supported countries](https://polar.sh/docs/merchant-of-record/supported-countries)).
    First candidate.
  - Lemon Squeezy also lists Indonesia
    ([supported countries](https://docs.lemonsqueezy.com/help/getting-started/supported-countries)).
    Second candidate.
  - Paddle: Indonesia was not found on the page checked; unconfirmed.
  - Fees: a third-party guide gives about 4–5% plus a small fixed amount per sale
    ([learnwithhasan](https://learnwithhasan.com/payment-gateways/country/indonesia/)); not yet
    checked against the official price pages.
- A local gateway for buyers in Indonesia can come later.

## Before the first sale

Each item must be done, or decided, before Organon is sold.

- [ ] 1. **The go decision.** A decision entry, and AGENTS.md changed from "never sold" to the new rule.
- [ ] 2. **Claude sign-in.** Chat mode runs Claude through the Agent SDK with the user's Claude account.
      Anthropic does not allow third-party products to offer claude.ai login without its approval and
      asks for API keys instead ([Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview)).
      Ask Anthropic for approval, or have buyers use API keys in chat mode. Whether running the user's
      own `claude` CLI in a terminal is treated the same way is not verified.
- [ ] 3. **Apple Developer ID and notarisation.** Today the app is signed with a local certificate. An app
      that people download needs a Developer ID signature and notarisation
      ([Developer ID](https://developer.apple.com/developer-id/)).
- [ ] 4. **Updates.** Organon publishes no update feed today. The repo is public since 2026-12-24
      ([D-113](../product/decisions.md#d-113--2026-12-24--the-repository-becomes-public)), but no
      builds are published, so releases need their own download host.
- [ ] 5. **Licence check in the app**, working offline for a while (see Privacy promise).
- [ ] 6. **WhatsApp bot (D-62).** Its library depends on GPL-3.0 `libsignal`. Selling the app is
      distribution, so the GPL's conditions apply. Options: write our own replacement, as OpenBot did,
      or leave the WhatsApp bot out of the sold app. The ban risk would also fall on buyers' numbers.
      As of 2026-12-31 the bot is not built (archived in [phase 10](phase-10-openbot-ideas.md)), so
      this applies only if it is built.
- [ ] 7. **The name.** The product gets a new brand that is not yet in use, chosen after the features are
      done (see "Where the product will live"). "Organon" is also the name of a large pharmaceutical
      company, Organon & Co. ([organon.com](https://www.organon.com)). Check trademarks in the software
      class for the new name before selling.
- [ ] 8. **Windows and Linux.** Developers worldwide use them; today Organon builds for macOS only. Can
      come after a macOS-only start.
- [ ] 9. **Terms of service, privacy policy, support channel.** Agents run with wide access to the
      buyer's machine; the terms must say who is responsible for what.
- [ ] 10. **Third-party notices complete:** the MIT notice of the upstream app, Ferdium (Apache-2.0),
    ferdium-recipes (MIT), and every library shipped.
- [ ] 11. **The company that receives payouts**, and its tax registration, as the MoR requires.

## Order

- [x] 1. **Superseded** (2026-12-12): do not require the separate Organon Next app or all stages
      from the [historical ideas catalogue](phase-10-openbot-ideas.md). Revisit release criteria only
      if the go decision is made.
- [ ] 2. Choose the brand, then create the new organisation and repo.
- [ ] 3. The prerequisites above.
- [ ] 4. A free beta with a few developers.
- [ ] 5. Paid plans.

## Open questions

- Price and plans (monthly, yearly, team).
- Which features are Pro.
- The brand name, after the features are done.

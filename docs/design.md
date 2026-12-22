# TokenVeil design

The reference for everything in `web/`. The values below live in `web/src/styles/tokens.css`; this file says why they exist and how to use them.

## The idea

A payslip travels in an envelope printed with a security tint on the inside. You can see that something is in there, you can read the address through the window, and you cannot read the content. TokenVeil does the same thing to a message, so the interface is the inside of that envelope.

Two worlds share every screen:

| | Real | Veiled |
| --- | --- | --- |
| Meaning | what you wrote, stays on your network | what left for the AI |
| Ground | warm paper | pale security blue |
| Value | plain text over light hatching, with a blue baseline | solid hexagon holding the token |
| Type | Archivo, normal width | Archivo, condensed |

The unique moment of the product is seeing what really left. The **Réel / Voilé** switch at the top of a conversation turns the whole sheet over. That switch, the hexagon and the hatching are the identity. Everything around them stays quiet.

## Principles

1. **Show, never claim.** No "100 % secure" badge. Show the exact text that left, let people copy it.
2. **One main action per screen.** Solid ink button. Everything else is quieter.
3. **Meaning never rests on colour.** Every state has an icon or a shape, and a word. No red against green anywhere: success is ink with a tick, danger is rust with a sign.
4. **A failure must look like a failure.** If masking breaks, the message visibly stays in the composer and the text says that nothing left.
5. **Short text.** A label, one sentence of help at most. Rare options are folded.
6. **The text does not jump.** Switching view keeps the message you were reading in place.

## Colour

Warm neutrals carry the interface, one blue carries the veil, one rust carries "in clear" and errors. Nothing else.

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| `--ground` | `#e6e1d6` | `#110f0b` | behind the sheet, sidebar |
| `--sheet` | `#fbfaf7` | `#1a1813` | main surface |
| `--raised` | `#ffffff` | `#25221b` | fields, user messages, menus |
| `--sunk` | `#f1eee7` | `#14120e` | wells, code |
| `--veiled` | `#e8ebf8` | `#161a2b` | the sheet, once veiled |
| `--ink` | `#1c1912` | `#ece8e1` | text, main button |
| `--ink-2` | `#504a3d` | `#bcb4a4` | secondary text |
| `--ink-3` | `#686153` | `#9d9585` | hints, metadata |
| `--line` | `#d6cfc0` | `#363126` | separators |
| `--edge` | `#8d8573` | `#776f5f` | field borders (3:1) |
| `--veil` | `#2b3fae` | `#aebcff` | blue text and icons |
| `--veil-solid` | `#2f45bd` | `#4358cf` | token, protected send |
| `--veil-mark` | `#c9d0f2` | `#38427c` | hatching under a real value |
| `--bare` | `#9c3b16` | `#f3a17e` | in clear, errors, deletion |
| `--bare-soft` | `#fbe9df` | `#3a2118` | ground of those messages |

Every text pair was measured at 4.5:1 or more, every field border at 3:1 or more. Blue is reserved: if it is blue, it is about the veil. Links in prose are ink, underlined.

## Type

Archivo, one family in three widths, self-hosted. The width carries meaning: text gets compressed when it is veiled.

- Wide (118 %, weight 640): page titles and the wordmark.
- Normal (100 %): interface and messages.
- Condensed (80 %, weight 620): tokens, nothing else.

JetBrains Mono is for material that is literally raw: the exact payload, code, keys, addresses to copy.

Sizes: 12, 13, 14 (interface), 15.5 (messages, 1.6 line height), 18, 22, 30. Nothing between, nothing smaller. Messages stay under 72 characters per line.

## Space and shape

Steps of 4: 4, 8, 12, 16, 24, 32, 48. Tight inside a group, wide between groups.

Radius says what a thing is: the sheet 14, a panel 10, a field or button 8. The token has no radius, it is a hexagon: that cut shape belongs to it and to the seal.

One shadow, for things that float (menus, dialogs). The sheet lies flat.

## Components

- **Token** (`Token.svelte`, `styles/token.css`): two faces, one element. The exact `<PERSON_1>` is what gets copied. Six families, each with its own hatching on the left cap: identity, contact, network, finance, secret, company term.
- **Seal** (`Seal.svelte`): hexagon in the margin of each message with the number of masked values. Opens the inspector. Other states: nothing to mask (empty hexagon), in clear (open hexagon, rust), not sent (barred).
- **View switch** (`ViewSwitch.svelte`): two halves, the veiled half is hatched.
- **Inspector**: the exact text that left, the table of tokens, a copy button. Docked beside the conversation on a wide screen, sheet on a phone.
- **Composer**: values found are hatched while you type. The strip under the field shows what will leave. Sending waits for a check of exactly that text.
- **Notice**: icon, sentence, one action. Full border, never a coloured bar on one side.
- **Form pages**: one column, 640 px, label above the field, help under it. Lists are lines, not cards.

## Motion

One authored moment: the view switch sweeps the sheet from left to right in 420 ms, like a hand turning a page. Everything else answers a gesture in 120 to 180 ms. `prefers-reduced-motion` removes the sweep and all movement.

## Do

- Use the word that people use: "masqué", "en clair", "parti", not "anonymisation pipeline".
- Say what happened, then what to do. "Rien n'est parti. Réessaie dans 20 secondes."
- Write strings in `lib/i18n/fr.ts`, then `en.ts`. The compiler refuses a missing one.

## Do not

- No blue for decoration, no hatching for decoration.
- No label in capitals above a title, no gradient text, no glow, no grid of identical cards.
- No `{@html}`: rendered Markdown goes through `lib/markdown`.
- No inline `style="..."` attribute: the Content-Security-Policy refuses it.
- No em-dash or en-dash.

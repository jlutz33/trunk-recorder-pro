# Architecture review, 2027-01-01

Reviewed at main `025d0432` (then `de7a71c3` for PR #558), about 90 merges and
23,500 added lines after the last review's fixes landed (`14a8cca4`,
2026-12-24; tracker `architecture-review-2026-12-24.md`). The question: did
the range add duplicated code or data objects, and did fixes or PRs that
looked at one small element introduce bugs or regressions elsewhere.

Seven read-only reviewers: voice and vocoders, trunking and the call engine,
the app layer, the binary (server, desktop, plugins, SDK), the Setup side of
the web, the dashboard and the wire, and PR #558 by itself. Nothing was
built or run for the review.

Marks:

- **V**: I read the cited code myself and the claim holds (by reading; no
  failing run backs it).
- **R**: a reviewer reported it; not re-checked. Confirm before fixing.

## Verdict

The mechanisms held. The vocoder choice is resolved once (`Recording::sound()`
→ `Decoder::play_by`); `frames::after_fade` is the one fade rule for trunked,
conventional and `Transmissions::note`; lost frames come from `FrameErrors`
for every consumer; ChannelsTo and Found ask Rust for every rule; there is one
`sortTable.tsx`, one `csvFile`, one `SitePick`; desktop menus are drawn from
one `status.rs`; no View leak in the new command (`shareNow`) or fields.

The drift has one shape: **a fix or a rule landed on one caller, one protocol
or one path, and its siblings kept the old behaviour.** #478 changed
`addSite` and `home_of` and missed a caller and the import path; #494 guarded
the conventional add and not the trunked one; #548 added a flag only one table
reads; #553 and #551 fixed DMR's header path only; #554 moved the fade rule
and left the taps and the encryption marks on the old one; #454 moved the
folder check and missed the startup caller.

## 1. Bugs

### Voice, encryption, taps (step 1)

- **B1 (V, pieces read; not traced end to end). Decrypted P25 Phase 1 voice is
  dropped after a 1–3 s fade.** #554, unreleased. `VoiceTracker::touch`
  (`trunk/tracker.rs:467`) no longer ends the transmission when it `goes_on`,
  so `Crypt.reported` stays true and `Decrypted` isn't told again
  (`trunk/voice.rs:445`). An LDU1 first after the fade pushes
  `Info{encrypted}`; `Transmissions::at` (`trunk/record.rs:226`) puts the mark
  on `next` (last audio > 0.5 s ago); `Transmissions::note` (`record.rs:172`)
  then sees `next != default`, so `goes_on` is false and a new `Tx` is pushed:
  encrypted, not decrypted, dropped. The same loss existed for 0.5–1 s gaps.
  Root: "encrypted" is re-said with every link control word, "decrypted" once
  a transmission. Test `a_fade_doesnt_divide_a_transmission` asserts the
  "encrypted meanwhile" case; no fade test has a cipher.
- **B2 (V for taps.rs; R for the plugin gate). A decrypted voice-frames tap
  loses `decrypted` after a fade.** `Streams` ends a tap stream after 0.5 s
  idle and clears `secret` (`trunk/taps.rs:219`, `:246`); only `Info{encrypted}`
  or `Decrypted` sets it again. `plugins/host.rs:~1039` gates `shareDecrypted`
  on the chunk's flag, so a plugin with it off can be sent decrypted voice.
  Older than the range; #554 widened it (Phase 1), Phase 2 had it (`Slot::talker`
  pushes `Info` only on a change). Same cause as D2.
- **B3 (V). DMR: a clear transmission after an encrypted one is dropped when
  its header is missed.** #551. `TrackerOut::Clear` only inside
  `if from == LcFrom::Header` (`dmr/voice.rs:183-189`); embedded LC only ORs
  `encrypted`. P25 recovers at the next ESS, NXDN at any VCALL.

### Calls and trunking (step 2)

- **B4 (V for radio.rs and calls.rs; R for the web). Unit-to-unit (#548): only
  the talkgroups table reads the flag.**
  - `stats/radio.rs:797-803`: the per-radio loop pushes `c.talkgroup` (the
    radio called) into `u.tgs` and `u.recent`; `tg_detail` (`:~1215`) builds
    talkers from `u.tgs`.
  - Trunked `CallManager::matches` (`trunk/calls.rs:1126`) and
    `one_conversation` ignore `unit_to_unit` (conventional compares it,
    `conventional.rs:~1625`): a private grant to radio N on a slot still held
    by group N refreshes the group's call; on TETRA it also inherits the
    marker (#549).
  - Web: `Listen.tsx` `catalog()` lists the called radio as a talkgroup;
    `Calls.tsx` links it to a talkgroup page; `OnAirChips` dedupes by
    talkgroup alone. `ListenFilter::matches`, client.js `listenWants` and
    `callsQuery` treat the two alike.
  - P25 conventional private calls never set it (`trunk/voice.rs:~1034`;
    `VoiceTracker::target()` knows the radio called and has no caller).
    Documented gap; fix if it falls out cleanly.
- **B5 (V for the wiring; on-air effect unknown). Late entry (#553) is wired
  for DMR only.** `late_entry` is set only at `dmr/trunking.rs:649`. TETRA's
  repeated D-SETUP goes through `Active::heard` (`tetra/site.rs:453`,
  `self.talker = c.radio.or(self.talker)`); NXDN `VCALL_ASSGN_DUP`
  (`nxdn/trunking.rs:~541`) sends an Update with `head.source`. Whether real
  cells name the originator or the current talker is not known: check the
  corpus before changing decoding.

### Sites, Setup, import (step 3)

- **B6 (V). `home_of` files a site under the first system on its network.**
  #478, in v0.8.3. `sites.rs:86-88`: `find` stops at the first system whose
  network agrees, then `which(s)` may be None → "a new site of A" though
  system B has the site. Prefer a system where `which(s)` is Some.
- **B7 (V). Adding a trunked system or site from Discovered can stop Start.**
  `addSite` (`controller.ts:2466-2500`) checks only `systemLacks`; #494's
  `recordsBeside` guards `putChannels` only (`controller.ts:2584`). The
  existing-system branch also sets `sys.enabled = true` on a system the user
  switched off. Shared fix: `records_beside` (homes.rs) for any system.
- **B8 (V). "Added [object Object]".** `dash/Systems.tsx:110`:
  `const name = addSite(…)`, which returns `Added {name, at}` since #478. No
  click test.
- **B9 (V). UHF/VHF SmartNet from an import gets the 800 MHz plan, enabled.**
  `directoryImport.tsx:165-166` leaves `bandplan` out when
  `smartnetFixedPlan` is undefined; `normalizeSite` fills `"800_standard"`
  (`config.ts:526`). Discovered uses `?? "400_custom"` (`controller.ts:2515`).
  See D5.
- **B10 (V, low). Two TETRA cells added from Discovered before recording
  become two systems.** `SAYS.tetra` sets `expect: {}` (`controller.ts:2512`);
  `addSite`'s existing-system branch keeps `expect`.
- **B11 (R, cosmetic). "N calls carried this run"** (`dash/data.ts:~513`)
  counts voice channels opened for trunked systems (`engine.rs:~1449`) and
  calls for conventional (#528). `docs/guides/dashboard.md:~142` says voice
  channels.

### The binary (step 4)

- **B12 (V). The startup folder check still probes the recordings root.**
  `main.rs:1283-1284` sets the path and checks before `set_within`, so
  `folder.rs:191` probes the root: #447's false "Can't write" at every start.
  From #454 (just before the range).
- **B13 (V). `call_folders` includes switched-off systems.** `folder.rs:56`
  iterates `cfg.systems` / `cfg.conventional`, not `active_systems()` /
  `active_conventional()`.
- **B14 (V). Mac Dock-only icon shows a stale Start failure.**
  `status.rs:160-167` clears `not_started` only in `now()`, which
  `macos.rs:207` doesn't reach without a menu-bar button. See D3.
- **B15 (R, low). A radio search can overwrite a newer list.** `ListRadios` /
  `FindRadios` (`server.rs:~2123`) take no `radios_asked` turn.
- **B16 (R, cosmetic, macOS). The Spotlight probe writes in the recordings
  root** (`spotlight.rs:~115`), not in `call_folders`.
- **B17 (V, low). `files::replace` temp names are unique since #532**
  (`files.rs:216`); a kill mid-write leaves `.{name}.{pid}-{n}.tmp` that
  nothing sweeps.
- **B18 (V; a decision). #476 changed `rec.listen({system})`'s meaning and
  `INTERFACE_API` is still 1** (`protocol.rs:428`), against its own rule.
  Raising it now marks every interface "Needs an update". Left for the user.

### Docs

- ProVoice ends after 1 s (`MAX_GAP_S`), docs say half a second:
  `docs/guides/recordings.md:98`, `:406`, `docs/configuration/recording.md:34`.
- "nor a gap over a second": `docs/developer/plugins/events.md:~348`,
  `docs/guides/recordings.md:~138` (Phase 1 is `FADE_S` = 3 s).
- `architecture.md:~724`: TETRA counts its own lost frames.
- `docs/troubleshooting.md:~45`, `docs/command-line.md:~90`: Windows with
  `--tray` shows a startup-failure dialog too.
- `unitToUnit` missing from `docs/api/README.md`; `retryS`, `macIcon` missing
  from `docs/api/llms.txt`.

## 2. Duplication

- **D1. Which configured system is this?** Rust `sites::home_of` (#478) and
  TypeScript `findExisting` → `sameSystem` (`directoryImport.tsx:225`,
  `config.ts:~653`). They disagree: `sameSystem` needs a WACN (never SmartNet,
  NXDN, TETRA by id), ignores what running sites say, compares control
  channels by exact Hz. Fix: import asks `home_of`; delete `sameSystem`.
- **D2. Does this gap divide a transmission?** `frames::after_fade` and
  `taps::Streams` (`TRANSMISSION_GAP_S` alone, `taps.rs:101`, `:246`). One
  call, two tap streams and `.sdr` files; cause of B2.
- **D3. Why recording didn't start:** `Recorder.not_started`
  (`desktop/status.rs:151`) and `ctx.phase.error` (`runtime.rs:~444` already
  sets it). Delete `not_started` (fixes B14).
- **D4. What running sites say of themselves:** `heardSites`
  (`controller.ts:2347`) filters `mismatch`; `maybeOf` (`rules.ts:233`) and
  `systemIdentity` (`controller.ts:2353`) don't, so a site locked onto a
  stranger's control channel lends its NAC to yours.
- **D5. SmartNet fallback band plan:** Discovered and import (B9).
- **D6. Decoded codeword to audio and `VoiceFrame`:** five copies
  (`dmr/voice.rs:~231`, `nxdn/voice.rs:~355`, `trunk/tdma.rs:~221`,
  `trunk/tracker.rs:~545`, `edacs/mod.rs:~130`); `lost` and `air` were added
  to each by hand. Phase 2 counts a tone as bad (`kind != Kind::Voice`), the
  others and `VoiceFrame::bad()` don't.
- **D7. Same control channel:** `SAME_CHANNEL_HZ` 100 Hz in `home_of`, 6 kHz
  `sameSignal` in `addSite` and `ownerOf`. A hand-typed control channel more
  than 100 Hz off reads as a new system in the scan panel.
- **D8. Network id fields:** `sites.rs:80` and `networkFields`
  (`config.ts:~416`). Belongs on `KindInfo`, generated into `SYSTEM_KINDS`.
- **D9. Which copies were not kept:** `copyKept` (`rules.ts:70`) and a
  hand-written list in `listen.ts:156`.
- **D10. The recorder's name:** `plugins/host.rs:~99` (#500) and
  `advertise.rs:~158`.
- **D11. Is this still the newest?** `newest::Newest` (#532) and the plugin
  host's own counter (`plugins/manage.rs:~448`, `~773`, `~948`).
- **D12. Two ways to hand a decoder its `Sound`** (#522): required by
  `VoiceTracker::new` / `ProVoice::new`, defaulted with `.sounding()` on
  `TdmaTracker`, `DmrVoice`, `NxdnVoice`.
- **D13. Where a call's file may be:** `frames.rs` `places()` and the closure
  in `archive.rs` `settle()`.
- **D14 (left). Believe it once repeated:** EDACS `Agreed<T>` (3 in a row) and
  P25 `BandPlan` (2, unknown ids at once). They differ by design. P25 WACN,
  System ID, RFSS and site are still taken from one block
  (`trunk/control.rs:371-379`): suspicion, not fixed here.
- **D15 (left). Lost-frame counters:** `VoiceGaps` plus Phase 1, Phase 2 and
  TETRA's own, for protocol reasons.
- **D16 (left). Site filter state:** Listen's pick (saved, by system name and
  site id) and the dashboard's `usePickedSites`; live calls carry only a site
  name. One matcher needs a site id on live calls, log lines and `callDropped`.

## 3. PR #558 (level each transmission)

All R (one reviewer, by reading). Only with `normalizeBy: "transmission"`; the
default path is unchanged, and there is no second list of transmissions
(`Transmissions` is the one; `talks()` derives from it and `sources`).

- **L1. A long tone or beep that is one of the system's own signals is
  levelled as a possible whistle.** `dsp/inband/pattern.rs` `info()` decides
  `Levelled` by kind alone; `save_call` (`trunk/record.rs`) ignores
  `cx.signals`, which the same function's `call_record` uses to name the same
  pattern. `Origin::Frame` (a vocoder tone frame can't be a whistle) is
  ignored too. Cause: **"is this lone long tone or beep somebody's?" is
  answered three times**: `trunk/conventional.rs:~1775` (`Long if fm => true`,
  else `signal::matching`), `trunk/engine.rs:~3072` (`Beep &&
  signals.is_empty()`), and `Levelled`. One helper, giving `Levelled::Alone`
  when it is somebody's.
- **L2 (left; partly deliberate, a test expects it). One talker named late in
  their own transmission is split into two gains** (`multisite.rs`
  `Held::talks`). The data can't tell whether the earlier radio was still
  talking. For the author.
- **L3 (left; doubtful in practice). `by_signal` stays set when the system
  later names the same radio** (`calls.rs` `note_source`).
- Docs: `CallSource`'s field list in `architecture.md:~1661` lacks `by_signal`
  and `signal`.

## 4. Order

1. Voice: B1, B2, B3, D2, D6, D12, and their docs.
2. Calls: B4, B5.
3. Sites and Setup: B6–B11, D1, D4, D5, D7, D8, D9.
4. The binary: B12–B17, D3, D10, D11, D13, remaining docs.
5. #558's findings.

## 5. Outcome

(Filled in as the steps land.)

### Step 1: voice, encryption, taps

| | Outcome |
|---|---|
| B1 | Done. Confirmed by a test on a conventional channel: back from a 0.6–1.3 s fade at an LDU2, 72 of 324 and 288 frames were kept; back at an LDU1, all. The 0.5–1 s case was in 0.9.0. What is said in a fade is of the transmission going on (`TxFlags::agrees`), and `Crypt::sync_lost` has "decrypted" told again after one, Phase 2 too. The same shape beside it: conventional, conversations off, link control ahead of its held voice split the call before the voice could say it was a fade (two calls); and a decrypted call cut at `maxCallS` lost its rest (`Transmissions::carried`) |
| B2, D2 | Done. `Streams` divides voice by `after_fade` (`TapPiece::faded`); `secret` ends with `Clear` or `Ended`, never by time or the 10-minute cut. A voice stream with no terminator now ends up to 3 s after its voice, not 0.5 s |
| B3 | Done. Confirmed by a test: the answer was left out whole, the terminator before it heard (missed too: the decoder's own test). The transmission's first link control says, header or embedded (`Slot::options`); a privacy header heard for it still overrules. NXDN has no such case (any VCALL says) |
| D6 | Done: `trunk/vocoder.rs`, used by all five. The decoders' own frame and bad-frame counts had no reader and are gone, and the disagreement over tones with them. Left: TETRA (ACELP, no FEC word as received) and `tool revoice` |
| D12 | Done: `Sound` is required by every constructor; `.sounding()` and `Decoder::set_sound` are gone |
| Docs | Done: ProVoice's 1 s, Phase 1's 3 s, who counts lost frames, `clean_share` |

Left as it was: on Phase 2, DMR and TETRA the same radio keying up again within a second, terminator and header both missed,
passes for a fade. A call split at a terminator keeps `decrypted` on the call (the safe way round).

Checked: the workspace's tests; the corpus (27 of 27 match); `captures/regress.sh`, every call and frame as before (one Phase 2
stream's file is written later in the log); CPU within 0.1 % on every decoding stage.

### Step 2: calls

| | Outcome |
|---|---|
| B4 | Done. One type says who a call is to: `Callee::{Group, Radio}` in the SDK (`CallRecord`, `CallInfo`, `Call`, `Message`, `LiveAudio` have `callee()`), `web/src/callee.ts` on the page. Confirmed: with the old `matches`, a private grant on the slot of the group of its number refreshes the group's call. Everything in the finding goes by it now, and what had the same fault beside it: the private call took the group's name, mode, Ignore and patches from the talkgroup file; `share.rs` sent the radio called to the directory as a talkgroup heard; lost calls linked it; a signal limited to talkgroups matched it; a slot's kept pre-roll, `gone`, `bounce_told`; `tgActive` / `unitActive` |
| B4, filters | `talkgroup` in `ListenFilter`, `listenWants` and `callsQuery` is a group's, not a private call's. A `listen` filter takes `unitToUnit` beside it for a radio's (Active calls' **Listen**). The same cases are asserted in Rust and client.js |
| B4, P25 conventional | Done: link control's target is the radio called (`VoiceTracker::callee`), on conventional channels only, since a trunked call's grant says who it is to. Filed under the radio, as DMR and NXDN were, not the row's default number. An answer would then have been a second call, as it was on DMR and NXDN: `Call::answered`, the trunked rule, is used there too |
| B5 | Left, on the evidence. **TETRA**: EN 300 392-2's D-SETUP has only the calling party (14.8.11); D-TX GRANTED has the transmitting one (14.8.46). The standard doesn't say what a repeated D-SETUP carries once the floor has changed. In the corpus (`s-8b9d2d4f2a5d1e76`, `s-f83c69f276a4c90a`) the two late D-SETUPs seen name a radio that was both caller and talker. **NXDN**: no capture has a `VCALL_ASSGN_DUP`; its sites repeat `VCALL_ASSGN`, one channel a transmission, and name its talker. To settle it: a capture of a TETRA cell repeating D-SETUP after another radio was granted the floor, and any NXDN site that sends DUP |
| L1 | Done: `inband::signal::known` (one of the system's signals, or named by tone frames) is what levels a lone long tone or beep by itself, and what keeps a steady conventional call. The engine's third test stays `signals.is_empty()`: it has the names in hand, and a beep named by tone frames alone is still no news |
| Docs | Done: `CallSource`'s `signal` and `by_signal`; `Callee`; the #548 entry |

Left as it was: a row's `TG` code matches the number the air gives, a radio's too; `recent` and `tgs` of a radio leave its private
calls out (rows already kept can still have them; its partners and counts have them); tone events, taps, plugin audio and delay
rules carry the number alone; on Phase 1 a trunked private call's target isn't compared with the grant.

Checked: the workspace's tests (on SQLite; no PostgreSQL here), the web's, and the corpus (27 of 27 match).

### Step 3: sites, Setup, import

| | Outcome |
|---|---|
| B6 | Done. Confirmed by a test on the old order: "a new site of the first". `home_of` asks, in order: a system of its network that has the site; one nothing it says is against that has it; a system of its network. The second comes before the third so that a system set up by its control channel alone keeps its site |
| D1, D7 | Done: `sites::system_listed` (most of the listed sites, each by `home_of`), `findExisting` keeps the links and the call signs, `sameSystem` is gone. One tolerance, `same_signal`: nothing in the code wanted 100 Hz, and the next channel (6.25 kHz) is still another. An import that updates a site doesn't add the channel it was told by again, a little off |
| D8 | Done: `IdField::of_network`, `KindInfo::network`, `SYSTEM_KINDS[…].network` |
| D4 | Done: `sitesHeard` (`config.ts`), by site id, for `homeOf`, `sitesListed`, `systemListed`, `maybeOf` (now by site in Rust too) and `networkOf`. `sameOnTheAir` had the same fault and a copy of `systemIdentity`'s rule; it uses both |
| B7 | Done. `records_beside(name, site?)`, for any system or a site of one. New and can't be recorded: off, and the notice says why. In a system that's on, only the new site is off (one lacking its channel list stopped Start as well). A switch that's off already is never turned on by `addSite`: it may be the user's. The scan's own **Add** still turns on what it was asked to set up, its radio being tuned to it, through the same check; the setup guide asks again once it has tuned the radios |
| B7, left | Another frequency for a site that must have all of its own (DMR, NXDN), out of reach: added as asked, and the notice is Start's refusal, as for a conventional channel put in a system picked. An import of sites no radio reaches: added on, as before; the to-do list says so |
| B8 | Done: `addSite` returns what was added, and `sayAdded(added)` is the one notice, for the Decode page, the scan and Discovered. Each is clicked in `siteAdded.test.tsx` |
| B9, D5 | Done: `smartnet::plan::usual_plan`, with `400_custom` off 800 and 900 MHz; a directory bundle without a plan too. What lacks one is added off, and the dialog says so. The test that looked at the bundle alone now adds it |
| B10 | Done. `expect: {}` came in with #478, which began passing the address and blanked it for TETRA to keep what #461's list had added (no address, for any kind but P25 and SmartNet); no reason given. A neighbour added has always had it |
| D9 | Done: `heardOn` asks `copyKept`; tested for every fate |
| B11 | Done: confirmed (one channel of two slots is one). The card says "voice channels opened this run"; what's counted is as it was |

### Step 4: the binary

| | Outcome |
|---|---|
| B12 | Done. `Folder::put` sets the path and the folders calls go to together, and nothing else sets either; startup asks `Folders::check(cfg)`. Tested with a locked root: nothing wrong is found, and the monitor's first tick has nothing new to check |
| B13 | Done: `call_folders` goes by `Config::recordings` (the systems that are on). None on: the folder of the config's own format, so #447's root isn't asked then either |
| B16 | Done: `Folder::dirs`, asked by the folder check and the Spotlight check alike (name, disk, its calls, the file written). Indexed if one of them is, excluded if all are |
| B14, D3 | Done: `not_started` is gone; `begin_recording` already put its error in `ctx.phase`. `macos.rs` and `windows.rs` needed no change |
| B15 | Partly as claimed. A search's answer couldn't overwrite a newer list: its connection waits for the command, so what's told to everyone comes after it. The other way round was real: a list begun earlier for a config change (asking a network radio takes seconds), or for a SoapyRemote server, was told after the answer and took the search's USRPs away, or lacked the newer server. `radio::Listings` has the turn for the config change, the watcher and `findRadios`. The newest also does what those it overtakes were to (search, ask), or dropping them would lose the search |
| B15, `listRadios` | Left answering its sender alone, with no turn. It's quick and without what a search found, so told to everyone it would take that from their lists. A list now has its slow parts first and the radios plugged in last, so a slower one isn't behind it |
| B15, left | A list made without a search still leaves out the USRPs and SoapySDR radios an earlier one found, as before (a config change or a SoapyRemote server, for everyone) |
| D11 | Done: `Runtimes::hosts` is a `Newest`; a host's notes carry its `Turn` |
| B17 | Done: `files::clear_temporary`, at startup once the port is ours, in the config's folder, `plugin-hold` and `interface-screenshots` (every folder the recorder writes so; not the corpus tool's cache). The exact name, a file, an hour old. By age and not by pid: in a container each run has the same one. Spotlight's leftovers go by the same `clear_leftovers` |
| B18 | Left for the user: whether to raise `INTERFACE_API` |
| D10 | Done: `platform::recorder_name`. Running plugins aren't told of a rename, as documented; nor is one restarted alone, whose `hello` is made with its host |
| D13 | Done: `archive::places` |
| Docs | Done: the startup dialog with `--tray`; `retryS` and `macIcon` in `llms.txt`; the `radios` message's audience, which the table had under "the sender only" |

Checked: the workspace's tests (macOS, SQLite), the web's, the schema, the wasm check. Windows: type-checked only, from a Mac with its C
libraries stubbed; neither built nor run. The Spotlight check over several folders wasn't tried against a real Spotlight.

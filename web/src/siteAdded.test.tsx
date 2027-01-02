// A trunked system or site added from where it was heard (the Decode page's neighbours, the scan's, Discovered), by its
// button: what the notice says, and that it never keeps what is recorded from starting (controller.ts `addSite`,
// `applySurvey`, `sayAdded`). `npm test`.
import { click, mount } from "./testDom.ts";
import "./testEnv.ts";
import assert from "node:assert/strict";
import { test } from "node:test";
import { defaultConfig, newAirspy, normalizeConventional, normalizeSystem, startProblem } from "./config.ts";
import { addFoundSite, addSite, applySurvey, foundSites, heardSites, siteHome, snapshot, start, systemCard, systemIdentity, transport, updateConfig } from "./controller.ts";
import { Neighbours } from "./dash/Systems.tsx";
import { runningSites } from "./dash/data.ts";
import { FoundPanel } from "./Found.tsx";
import { foundSignal } from "./foundTest.ts";
import { CoverageStep } from "./Onboarding.tsx";
import type { AdjacentSite, Config, EngineStatus, FoundSignal, SiteIdentity, SurveyMonitor, SurveySuggestion, System, SystemStatus } from "./protocol.ts";
import { maybeOf } from "./rules.ts";
import { SurveyPanel } from "./Survey.tsx";

let version = 1;
transport.send = () => {};
/** Connected, set up as `systems` say with `radios` radios on auto; `more`: of the config. */
function connect(radios: number, systems: System[], more: Partial<Config> = {}): void {
  transport.onConnection(true);
  // (An edit of the test before is saved first: a config isn't taken over one.)
  start();
  transport.onMessage({ type: "configSaved", version: ++version });
  const sources = Array.from({ length: radios }, (_, i) => ({ ...newAirspy(), id: i + 1, serial: `${i}`, rateHz: 6e6, centerHz: 0 }));
  systems.forEach((x, k) => x.sites.forEach((y, j) => (y.id ??= 10 * k + j + 1)));
  transport.onMessage({ type: "config", config: { ...defaultConfig(), sources, systems, ...more }, version: ++version });
  transport.onMessage({ type: "hello", version: "test", platform: "test", api: 1, access: "control", surveyBands: [{ name: "800", label: "800 MHz", loHz: 851e6, hiHz: 869e6 }] as never, capabilities: [] });
  transport.onMessage({ type: "survey", stage: "idle" });
  transport.onMessage({ type: "status", status: { systems: [], recording: 0 } as unknown as EngineStatus, sources: [], load: 0, calls: [] });
}
const config = () => snapshot().config!;
const at = (site: number, more: SiteIdentity = {}): SiteIdentity => ({ wacn: 0xbee00, sysId: 0x954, rfss: 1, site, ...more });
const p25 = (shortName: string, site: number, hz: number, more: Partial<System> = {}): System => ({ ...normalizeSystem({ shortName, type: "p25", controlChannelsHz: [hz], expect: at(site) }), ...more });
/** Running: each system's first site as `says` has it. */
function running(says: { identity: SiteIdentity; mismatch?: string; adjacent?: AdjacentSite[] }[]): void {
  const systems = config().systems.slice(0, says.length).map((s, index) => ({
    index, id: s.id ?? 0, key: `sys/${s.shortName}`, shortName: s.shortName, activeCalls: 0, recording: 0, callsConcluded: 0,
    sites: [{ index, siteId: s.sites[0].id, key: `sys/${s.shortName}`, name: s.shortName, nowS: 1, controlChannelHz: s.sites[0].controlChannelsHz[0], source: 0, good: 9, bad: 0, modulation: null, activeCalls: 0, recording: 0, callsConcluded: 0, mismatch: null, adjacent: [], ...says[index] }],
  })) as unknown as SystemStatus[];
  transport.onMessage({ type: "status", status: { systems, recording: 0 } as unknown as EngineStatus, sources: [], load: 0, calls: [] });
}
const button = (el: HTMLElement, what: string) => [...el.querySelectorAll("button")].find((b) => b.textContent === what || b.getAttribute("aria-label") === what || b.getAttribute("data-label") === what)!;
const added = (): string => {
  const said = snapshot().notice ?? "";
  assert.doesNotMatch(said, /\[object|undefined|null|NaN/);
  return said;
};

test("Add on the Decode page's neighbouring sites: the site is added, and the notice names it", () => {
  connect(1, [p25("metro", 1, 851_012_500)]);
  running([{ identity: at(1), adjacent: [{ identity: at(2), freqHz: 852_012_500 }] }]);
  const s = snapshot();
  click(button(mount(<Neighbours s={s} sites={runningSites(s.status!.systems)} />).at, "Add"));
  assert.deepEqual(config().systems[0].sites.map((x) => [x.controlChannelsHz, x.enabled]), [[[851_012_500], true], [[852_012_500], true]]);
  assert.equal(added(), "Added 852.01250 MHz (WACN BEE00 · SysID 954 · RFSS 1 · Site 2) to metro-1-2, a site of metro. It's recorded from the next Start.");
});

test("Add on the scan's neighbouring sites, and Set up in Discovered, say it the same way", () => {
  connect(1, [p25("metro", 1, 851_012_500)]);
  const monitor: SurveyMonitor = {
    freqHz: 851_012_500, kind: "p25", heardHz: 851_012_500, identity: at(1), advertisedHz: 851_012_500, secondary: [], adjacent: [{ identity: at(2), freqHz: 852_012_500 }], voice: [], idens: 1, good: 50, bad: 0, modulation: "C4FM",
    snrDb: 20, offsetHz: 0, ppm: 0, gain: { state: "off", steps: [], bestDb: null }, elapsedS: 5, ready: true, smartnet: null,
  };
  transport.onMessage({ type: "survey", stage: "monitoring", source: 0, candidates: [], monitor, suggest: null, progress: null, sites: [] } as never);
  click(button(mount(<SurveyPanel c={config()} />).at, "Add"));
  assert.match(added(), /^Added 852\.01250 MHz \(WACN .* Site 2\) to metro-1-2, a site of metro\. It's recorded/);
  transport.onMessage({ type: "survey", stage: "idle" });
  transport.onMessage({ type: "found", signals: [foundSignal({ freqHz: 853_012_500, kind: "control", identity: at(3) })] });
  click(button(mount(<FoundPanel c={config()} onSetUp={() => {}} />).at, "Add site to metro"));
  assert.match(added(), /^Added 853\.01250 MHz \(WACN .* Site 3\) to metro-1-3, a site of metro\. It's recorded/);
});

const found = (f: FoundSignal) => addFoundSite(foundSites([f])[0]);
const switches = () => config().systems.map((x) => [x.shortName, x.enabled, x.sites.map((y) => y.enabled)]);

test("a system or site the radios can't take beside what's on is added off, and says why; Start still can", () => {
  const conventional = [normalizeConventional({ shortName: "low", channels: [{ freqHz: 442.1e6, mode: "fm", name: "", enabled: true }] })];
  const far = foundSignal({ freqHz: 851_012_500, kind: "control", identity: at(1) });
  connect(1, [], { conventional });
  assert.equal(startProblem(config()), null);
  assert.equal(found(far).but, "Its Record is off: no radio reaches it beside what's on.");
  assert.deepEqual(switches(), [["p25-954-1-1", false, [true]]]);
  assert.equal(startProblem(config()), null);
  // With a radio for it, on.
  connect(2, [], { conventional });
  assert.equal(found(far).but, null);
  assert.deepEqual(switches(), [["p25-954-1-1", true, [true]]]);
  // A site of a system that is on: that site alone is off.
  connect(1, [p25("metro", 1, 851_012_500)]);
  assert.equal(addSite([460_012_500], at(2), "p25", { shortName: "metro", same: true }).but, "Its Record is off: no radio reaches it beside what's on.");
  assert.deepEqual(switches(), [["metro", true, [true, false]]]);
  assert.equal(startProblem(config()), null);
  // So is one that lacks what the air doesn't tell.
  connect(1, [normalizeSystem({ shortName: "ed", type: "edacs", controlChannelsHz: [856_012_500], lcnTableHz: { "1": 856_012_500 } })]);
  assert.match(addSite([857_012_500], { site: 2 }, "edacs", { shortName: "ed", same: true }).but!, /^Its Record is off: an EDACS site needs its channel list/);
  assert.deepEqual([switches(), startProblem(config())], [[["ed", true, [true, false]]], null]);
});

test("adding to a system that's switched off leaves it off, and says so; a site that's off too", () => {
  connect(2, [p25("metro", 1, 851_012_500, { enabled: false }), p25("other", 1, 853_012_500)]);
  assert.equal(addSite([852_012_500], at(2), "p25", { shortName: "metro", same: true }).but, "metro's Record is off.");
  assert.deepEqual(switches()[0], ["metro", false, [true, true]]);
  const sys = p25("metro", 1, 851_012_500);
  sys.sites.push({ ...structuredClone(sys.sites[0]), name: "south", controlChannelsHz: [852_012_500], expect: at(2), enabled: false });
  connect(1, [sys]);
  const more = addSite([853_012_500], at(2), "p25");
  assert.deepEqual([more.name, more.but], ["south, a site of metro", "Its Record is off."]);
  assert.deepEqual([switches()[0], config().systems[0].sites[1].controlChannelsHz], [["metro", true, [true, false]], [852_012_500, 853_012_500]]);
});

test("a frequency a site must have that no radio reaches: added to it as asked, with what Start now says", () => {
  connect(1, [normalizeSystem({ shortName: "cap", type: "dmr", controlChannelsHz: [451_012_500], expect: { network: 5, site: 1 } })]);
  const { but } = addSite([461_012_500], { network: 5, site: 1 }, "dmr");
  assert.match(but!, /^cap: DMR frequencies outside/);
  assert.equal(but, startProblem(config()));
});

test("what the scan found is switched on, its radio being tuned to it, unless what's on couldn't start then", () => {
  const sug = (site: number, hz: number): SurveySuggestion => ({
    type: "p25", bandplan: null, controlChannels: [hz], ppm: null, ppmApply: null, gainDb: null, centerHz: hz + 500_000, voiceCovered: 0, voiceTotal: 0, spanHz: 0, identity: at(site), voiceChannels: [],
  });
  connect(1, []);
  assert.equal(applySurvey(0, sug(1, 851_012_500), "new").but, null);
  assert.deepEqual(switches(), [["p25-954-1-1", true, [true]]]);
  // Its radio is the only one over another system, and stays there.
  const far = applySurvey(0, sug(2, 460_012_500), { system: 0, site: "new" });
  assert.deepEqual([far.centered, far.but, switches()[0][2]], [false, "Its Record is off: no radio reaches it beside what's on.", [true, false]]);
  assert.equal(startProblem(config()), null);
  // Asked for in place of a site of a system that was off: on again.
  connect(1, [p25("metro", 1, 851_012_500, { enabled: false })]);
  assert.equal(applySurvey(0, sug(1, 852_012_500), { system: 0, site: 0 }).but, null);
  assert.deepEqual(switches(), [["metro", true, [true]]]);
});

test("the setup guide's system, off while its radio was elsewhere, is on once the guide has tuned the radio to it", () => {
  connect(1, [p25("metro", 1, 851_012_500)]);
  const { at: to, but } = addFoundSite({ type: "dmr", signals: [foundSignal({ freqHz: 460_012_500, kind: "dmrControl" })], identity: {} });
  assert.match(but!, /Record is off/);
  assert.deepEqual(switches().map((x) => x[1]), [true, false]);
  // (The guide's only one: what it's tuned away from is switched off.)
  updateConfig((c) => void (c.systems[0].enabled = false));
  const page = mount(<CoverageStep c={config()} found={{ system: systemCard(config(), to!.system), source: 0, sug: null, voice: [] }} onNext={() => {}} onBack={() => {}} />).at;
  click([...page.querySelectorAll("button")].at(-1)!);
  assert.deepEqual([switches().map((x) => x[1]), startProblem(config())], [[false, true], null]);
});

test("TETRA: two cells of a network found before anything is recorded are two sites of one system", () => {
  connect(1, []);
  const cell = (site: number, mainHz: number) => foundSignal({ freqHz: mainHz, kind: "tetra", identity: { mcc: 310, network: 42, colorCode: 17, site }, tetra: { mainHz } as never });
  assert.equal(found(cell(401, 858_562_500)).name, "tetra-401");
  assert.equal(found(cell(402, 857_762_500)).name, "tetra-401-402, a site of tetra-401");
  assert.deepEqual(config().systems.map((x) => x.sites.map((y) => y.expect.site)), [[401, 402]]);
});

test("a site on another system's control channel says who that is, not who its own system is", () => {
  const sys = (n: number, hz: number) => normalizeSystem({ shortName: `s${n}`, type: "p25", controlChannelsHz: [hz] });
  connect(1, [sys(1, 851_012_500)]);
  const voice = foundSignal({ freqHz: 853_012_500, kind: "p25", identity: { nac: 0x293 } });
  const asked = () => [heardSites().length, systemIdentity(config().systems[0]).sysId, maybeOf(config(), heardSites(), voice), siteHome(config(), "p25", at(9))?.system];
  running([{ identity: at(1, { nac: 0x293 }) }]);
  assert.deepEqual(asked(), [1, 0x954, "s1", 0]);
  running([{ identity: at(1, { nac: 0x293 }), mismatch: "SysID 954 (expected 3)" }]);
  assert.deepEqual(asked(), [0, undefined, undefined, undefined]);
});

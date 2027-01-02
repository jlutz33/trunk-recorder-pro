// Who a call is to: a talkgroup or, for a private call, one radio (the recorder's own `Callee`). A system's
// talkgroups and its radios are numbered apart, so a call's `talkgroup` alone doesn't say which: what compares,
// looks up, names or links a call goes by this, not by the number.

import type { CallRecord, CallView, DroppedCall, ListenFilter } from "./protocol.ts";

export interface Callee {
  talkgroup: number;
  /** `talkgroup` is a radio, called unit to unit. */
  unitToUnit: boolean;
}

/** Who a call is to: one on the air, lost, or a saved call's record. */
export const calleeOf = (c: CallView | DroppedCall | CallRecord): Callee => ({ talkgroup: c.talkgroup, unitToUnit: !!("unit_to_unit" in c ? c.unit_to_unit : (c as CallView).unitToUnit) });

/** Its talkgroup; null for a private call. */
export const groupOf = (c: CallView | DroppedCall | CallRecord): number | null => (calleeOf(c).unitToUnit ? null : c.talkgroup);

/** One to tell callees apart by. */
export const calleeKey = (c: Callee) => `${c.unitToUnit ? "radio" : "tg"}:${c.talkgroup}`;

/** By number: "TG 101", or "Radio 5004" (`id`: its ID as shown, where that isn't the number: unitIdOf). */
export const calleeText = (c: Callee, id: string = String(c.talkgroup)) => (c.unitToUnit ? `Radio ${id}` : `TG ${c.talkgroup}`);

/** The part of a `listen` filter that wants only calls to it. */
export const calleeFilter = (c: Callee): ListenFilter => (c.unitToUnit ? { talkgroup: c.talkgroup, unitToUnit: true } : { talkgroup: c.talkgroup });

// Our copy of the desk-wide settings (sources, head amps, sends, buses, DCAs, mute groups, FX),
// filled from `mixer-feedback` `mix` messages and from our own changes. Pure functions only.

import type { Capabilities, FxParamInfo, MixParam } from "../../shared/types";

export interface Bus { fader: number; muted: boolean; name: string; toMain: boolean }
export interface Dca { fader: number; muted: boolean; name: string }
export interface Fx { kind: number | null; source: number | null; params: Record<number, number>; rtnFader: number; rtnMuted: boolean }

export interface DeskState {
  /** Channel → source index (Capabilities.sources). */
  sources: Record<number, number>;
  /** X Air: channel takes its USB return. */
  usb: Record<number, boolean>;
  /** X32 routing value per block (0-based). */
  routing: Record<number, number>;
  headamps: Record<number, { gain: number; phantom: boolean }>;
  /** "channel/bus" → send. */
  sends: Record<string, { level: number; on: boolean }>;
  buses: Record<number, Bus>;
  dcas: Record<number, Dca>;
  dcaMask: Record<number, number>;
  muteMask: Record<number, number>;
  muteGroups: Record<number, boolean>;
  fx: Record<number, Fx>;
  /** "channel/fx" → level (X Air direct FX sends). */
  fxSends: Record<string, number>;
}

export const emptyDesk = (): DeskState => ({
  sources: {},
  usb: {},
  routing: {},
  headamps: {},
  sends: {},
  buses: {},
  dcas: {},
  dcaMask: {},
  muteMask: {},
  muteGroups: {},
  fx: {},
  fxSends: {},
});

const bus0 = (): Bus => ({ fader: 0.75, muted: false, name: "", toMain: false });
const dca0 = (): Dca => ({ fader: 0.75, muted: false, name: "" });
const fx0 = (): Fx => ({ kind: null, source: null, params: {}, rtnFader: 0.75, rtnMuted: false });
const head0 = { gain: 0, phantom: false };
export const sendKey = (channel: number, bus: number) => `${channel}/${bus}`;
export const sendOf = (d: DeskState, channel: number, bus: number) => d.sends[sendKey(channel, bus)] ?? { level: 0, on: true };

/** Apply one desk setting (returns a new state; untouched parts are shared). */
export function applyMix(d: DeskState, p: MixParam): DeskState {
  switch (p.param) {
    case "input_source":
      return { ...d, sources: { ...d.sources, [p.channel]: p.source } };
    case "usb_return":
      return { ...d, usb: { ...d.usb, [p.channel]: p.on } };
    case "input_routing":
      return { ...d, routing: { ...d.routing, [p.block - 1]: p.value } };
    case "preamp_gain":
      return { ...d, headamps: { ...d.headamps, [p.headamp]: { ...(d.headamps[p.headamp] ?? head0), gain: p.db } } };
    case "phantom":
      return { ...d, headamps: { ...d.headamps, [p.headamp]: { ...(d.headamps[p.headamp] ?? head0), phantom: p.on } } };
    case "send_level": {
      const k = sendKey(p.channel, p.bus);
      return { ...d, sends: { ...d.sends, [k]: { ...sendOf(d, p.channel, p.bus), level: p.level } } };
    }
    case "send_on": {
      const k = sendKey(p.channel, p.bus);
      return { ...d, sends: { ...d.sends, [k]: { ...sendOf(d, p.channel, p.bus), on: p.on } } };
    }
    case "bus_fader":
    case "bus_mute":
    case "bus_name":
    case "bus_to_main": {
      const b = { ...(d.buses[p.bus] ?? bus0()) };
      if (p.param === "bus_fader") b.fader = p.level;
      if (p.param === "bus_mute") b.muted = p.muted;
      if (p.param === "bus_name") b.name = p.name;
      if (p.param === "bus_to_main") b.toMain = p.on;
      return { ...d, buses: { ...d.buses, [p.bus]: b } };
    }
    case "dca_fader":
    case "dca_mute":
    case "dca_name": {
      const x = { ...(d.dcas[p.dca] ?? dca0()) };
      if (p.param === "dca_fader") x.fader = p.level;
      if (p.param === "dca_mute") x.muted = p.muted;
      if (p.param === "dca_name") x.name = p.name;
      return { ...d, dcas: { ...d.dcas, [p.dca]: x } };
    }
    case "dca_assign":
      return { ...d, dcaMask: { ...d.dcaMask, [p.channel]: p.mask } };
    case "mute_group_assign":
      return { ...d, muteMask: { ...d.muteMask, [p.channel]: p.mask } };
    case "mute_group":
      return { ...d, muteGroups: { ...d.muteGroups, [p.group]: p.on } };
    case "fx_type":
    case "fx_param":
    case "fx_source":
    case "fx_return_fader":
    case "fx_return_mute": {
      const f = { ...(d.fx[p.fx] ?? fx0()) };
      if (p.param === "fx_type") f.kind = p.kind;
      if (p.param === "fx_param") f.params = { ...f.params, [p.index]: p.value };
      if (p.param === "fx_source") f.source = p.source;
      if (p.param === "fx_return_fader") f.rtnFader = p.level;
      if (p.param === "fx_return_mute") f.rtnMuted = p.muted;
      return { ...d, fx: { ...d.fx, [p.fx]: f } };
    }
    case "fx_send":
      return { ...d, fxSends: { ...d.fxSends, [sendKey(p.channel, p.fx)]: p.level } };
  }
}

export const busOf = (d: DeskState, n: number) => d.buses[n] ?? bus0();
export const dcaOf = (d: DeskState, n: number) => d.dcas[n] ?? dca0();
export const fxOf = (d: DeskState, n: number) => d.fx[n] ?? fx0();

/** Source a channel uses (desk default until read: X32 In N = N, X Air In N = N-1). */
export function sourceOf(caps: Capabilities, d: DeskState, channel: number): number {
  return d.sources[channel] ?? (caps.routing.length ? channel : channel - 1);
}

/** Head amp behind a source given the desk's routing — mirrors `Capabilities::headamp_for` (params.rs). */
export function headampFor(caps: Capabilities, d: DeskState, source: number): number | null {
  const s = caps.sources.find((x) => x.index === source);
  if (!s) return null;
  if (s.block !== null) {
    const v = d.routing[s.block] ?? caps.default_routing[s.block];
    const opt = caps.routing.find((o) => o.value === v);
    return opt && opt.headamp_base !== null ? opt.headamp_base + s.offset : null;
  }
  return s.headamp;
}

/** "In 5 · Local 5", "In 9 · AES50-A 1", "USB L". */
export function sourceLabel(caps: Capabilities, d: DeskState, source: number): string {
  const s = caps.sources.find((x) => x.index === source);
  if (!s) return `Source ${source}`;
  if (s.block !== null) {
    const v = d.routing[s.block] ?? caps.default_routing[s.block];
    const opt = caps.routing.find((o) => o.value === v);
    if (opt) return `${s.label} · ${opt.port} ${opt.first + s.offset}`;
  }
  return s.label;
}

/** Why a feature is missing on this desk (one line), or null. */
export const why = (caps: Capabilities | null | undefined, feature: string) =>
  caps?.unsupported.find((n) => n.feature === feature)?.reason ?? null;
export const untested = (caps: Capabilities | null | undefined, feature: string) => !!caps?.untested.includes(feature);

/** FX parameter: desk 0..1 ↔ real units (mirrors fx.rs to_value / to_norm). */
export function fxValue(p: FxParamInfo, norm: number): number {
  const x = Math.min(1, Math.max(0, norm));
  if (p.options.length) return Math.round(x * (p.options.length - 1));
  return p.curve === "log" ? p.lo * Math.pow(p.hi / p.lo, x) : p.lo + x * (p.hi - p.lo);
}
export function fxNorm(p: FxParamInfo, v: number): number {
  if (p.options.length) return Math.min(1, Math.max(0, Math.round(v) / Math.max(1, p.options.length - 1)));
  const c = Math.min(Math.max(p.lo, p.hi), Math.max(Math.min(p.lo, p.hi), v));
  const n = p.curve === "log" ? Math.log(c / p.lo) / Math.log(p.hi / p.lo) : (c - p.lo) / (p.hi - p.lo);
  return Math.min(1, Math.max(0, n));
}
export function fmtFx(p: FxParamInfo, v: number): string {
  if (p.options.length) return p.options[Math.round(v)] ?? String(v);
  if (p.unit === "Hz") return v >= 1000 ? `${(v / 1000).toFixed(v >= 10000 ? 1 : 2)} kHz` : `${Math.round(v)} Hz`;
  if (p.unit === "ms") return v >= 1000 ? `${(v / 1000).toFixed(2)} s` : `${v.toFixed(v < 10 ? 1 : 0)} ms`;
  if (p.unit === "s") return `${v.toFixed(2)} s`;
  if (p.unit === "dB") return `${v > 0 ? "+" : ""}${v.toFixed(1)} dB`;
  if (p.unit === "%") return `${Math.round(v)}%`;
  return `${v.toFixed(Math.abs(p.hi - p.lo) <= 5 ? 2 : 0)}${p.unit && p.unit !== "" ? ` ${p.unit}` : ""}`;
}

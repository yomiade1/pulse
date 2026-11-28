// How far a listening port reaches, from its binding and the Windows Firewall verdict the engine attached.
import type { PortRow } from './types';

export interface Exposure {
  /** Other devices can probably connect. */
  open: boolean;
  label: string;
  tone: string;
  detail: string;
}

export function exposure(r: PortRow): Exposure {
  if (r.Binding === 'loopback') return { open: false, label: 'Not needed', tone: 'ok', detail: 'Bound to loopback: only programs on this PC can connect.' };
  const fw = r.Firewall;
  const rule = fw?.Rule ? ` (rule “${fw.Rule}”)` : '';
  switch (fw?.State) {
    case 'allowed': return { open: true, label: 'Allowed', tone: 'warn', detail: `Windows Firewall allows connections from the network${rule}.` };
    case 'allowed by default': return { open: true, label: 'Allowed', tone: 'warn', detail: 'Windows Firewall allows inbound connections by default on the active network.' };
    case 'off': return { open: true, label: 'Firewall off', tone: 'crit', detail: 'Windows Firewall is off for the active network, so other devices can connect.' };
    case 'blocked': return { open: false, label: 'Blocked', tone: 'ok', detail: `Windows Firewall blocks connections from the network${rule}.` };
    case 'blocked by default': return { open: false, label: 'Blocked', tone: 'ok', detail: 'No inbound rule allows it, so Windows Firewall blocks connections from the network.' };
    default: return { open: true, label: 'Unknown', tone: '', detail: 'Windows Firewall rules could not be read; other devices may be able to connect.' };
  }
}

/** The address to connect to: loopback and wildcard bindings are reached through localhost. */
export function portAddress(r: PortRow): string {
  const host = r.Address === '0.0.0.0' || r.Address === '127.0.0.1' ? 'localhost'
    : r.Address === '::' || r.Address === '::1' ? 'localhost'
    : r.Address.includes(':') ? `[${r.Address}]` : r.Address;
  return `${host}:${r.Port}`;
}

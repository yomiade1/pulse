import { describe, expect, it } from 'vitest';
import { exposure, portAddress } from '../../src/lib/ports';
import type { PortRow } from '../../src/lib/types';

const row = (o: Partial<PortRow>): PortRow => ({ Protocol: 'TCP listen', Address: '0.0.0.0', Port: 3000, Pid: 1, Created: '1', Process: 'node.exe', Binding: 'wildcard', IdentityStatus: 'verified', ...o });

describe('port exposure', () => {
  it('uses the firewall verdict for network bindings', () => {
    expect(exposure(row({ Binding: 'loopback', Firewall: { State: 'local', Rule: null } })).open).toBe(false);
    const allowed = exposure(row({ Firewall: { State: 'allowed', Rule: 'Node.js' } }));
    expect([allowed.open, allowed.label]).toEqual([true, 'Allowed']);
    expect(allowed.detail).toContain('“Node.js”');
    expect(exposure(row({ Firewall: { State: 'blocked by default', Rule: null } })).open).toBe(false);
    expect(exposure(row({ Firewall: { State: 'off', Rule: null } })).tone).toBe('crit');
    expect(exposure(row({})).label).toBe('Unknown');
    expect(exposure(row({ Firewall: null })).open).toBe(true);
  });

  it('gives an address a browser or client can use', () => {
    expect(portAddress(row({}))).toBe('localhost:3000');
    expect(portAddress(row({ Address: '::', Port: 5432 }))).toBe('localhost:5432');
    expect(portAddress(row({ Address: '192.168.1.24', Port: 49664 }))).toBe('192.168.1.24:49664');
    expect(portAddress(row({ Address: 'fe80::1', Port: 80 }))).toBe('[fe80::1]:80');
  });
});

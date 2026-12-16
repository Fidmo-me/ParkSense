// AI-DRAFT: review and understand before use (rule A3.3).
//
// Event/results store behind an interface. The UI and trends code depend only on EventStore.
// - MemoryStore (this file): in-memory, tested.
// - IndexedDB adapter: src/store-idb.ts (thin, NOT tested offline, see that file).
import type { Packet } from "./proto.ts";
import { encode, hasTime, toHex } from "./proto.ts";

export interface StoredRecord {
  /** Stable id = hex of the encoded 22-byte packet. Re-delivery of the same packet gives the same id. */
  id: string;
  packet: Packet;
  /** Unix seconds when the app received it (0 if unknown). Informational only. */
  receivedAtS: number;
}

export interface ListQuery {
  /** Only these packet types (all if omitted). */
  types?: readonly number[];
  /** Inclusive lower bound on packet.timestampS. */
  fromS?: number;
  /** Exclusive upper bound on packet.timestampS. */
  toS?: number;
}

export interface EventStore {
  /** Returns true if added, false if an identical packet was already stored (duplicate). */
  add(packet: Packet, receivedAtS?: number): Promise<boolean>;
  /** Sorted by packet.timestampS ascending, ties broken by id. */
  list(query?: ListQuery): Promise<StoredRecord[]>;
  clear(): Promise<void>;
}

export function recordId(packet: Packet): string {
  return toHex(encode(packet));
}

export function matches(rec: StoredRecord, q: ListQuery): boolean {
  const p = rec.packet;
  if (q.types && !q.types.includes(p.type)) return false;
  if (q.fromS !== undefined && p.timestampS < q.fromS) return false;
  if (q.toS !== undefined && p.timestampS >= q.toS) return false;
  return true;
}

export function compareRecords(a: StoredRecord, b: StoredRecord): number {
  if (a.packet.timestampS !== b.packet.timestampS) return a.packet.timestampS - b.packet.timestampS;
  return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

/**
 * The newest `limit` records for the log, newest first. A record without a time is placed by its
 * receive time: its timestampS is a small number, so it would sink to the bottom and be the first
 * to fall out of the limit.
 */
export function newestFirst(records: readonly StoredRecord[], limit: number): StoredRecord[] {
  const at = (r: StoredRecord): number => (hasTime(r.packet) ? r.packet.timestampS : r.receivedAtS);
  return [...records].sort((a, b) => at(b) - at(a) || compareRecords(b, a)).slice(0, limit);
}

export class MemoryStore implements EventStore {
  private readonly records = new Map<string, StoredRecord>();

  async add(packet: Packet, receivedAtS = 0): Promise<boolean> {
    const id = recordId(packet);
    if (this.records.has(id)) return false;
    // Copy so later mutation of the caller's object cannot change stored data.
    this.records.set(id, { id, packet: { ...packet }, receivedAtS });
    return true;
  }

  async list(query: ListQuery = {}): Promise<StoredRecord[]> {
    return [...this.records.values()]
      .filter((r) => matches(r, query))
      .sort(compareRecords)
      .map((r) => ({ ...r, packet: { ...r.packet } }));
  }

  async clear(): Promise<void> {
    this.records.clear();
  }
}

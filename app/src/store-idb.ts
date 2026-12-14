// AI-DRAFT: review and understand before use (rule A3.3).
//
// IndexedDB adapter for EventStore. THIN AND NOT TESTED: Node has no IndexedDB, and the project
// forbids installing a fake (fake-indexeddb). It must be checked manually in a browser.
// It reuses matches/compareRecords from store.ts so filtering/sorting behaviour is the same as MemoryStore.
// Written against the standard IndexedDB API (no types available offline, hence the loose typing).
import type { Packet } from "./proto.ts";
import type { EventStore, ListQuery, StoredRecord } from "./store.ts";
import { compareRecords, matches, recordId } from "./store.ts";

const DB_NAME = "parksense";
const STORE_NAME = "records";

function req<T>(r: any): Promise<T> {
  return new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result as T);
    r.onerror = () => reject(r.error);
  });
}

function done(tx: any): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
}

export class IdbStore implements EventStore {
  private dbPromise: Promise<any> | null = null;

  private db(): Promise<any> {
    if (!this.dbPromise) {
      const open = (globalThis as any).indexedDB.open(DB_NAME, 1);
      open.onupgradeneeded = () => {
        open.result.createObjectStore(STORE_NAME, { keyPath: "id" });
      };
      this.dbPromise = req<any>(open);
    }
    return this.dbPromise;
  }

  async add(packet: Packet, receivedAtS = 0): Promise<boolean> {
    const db = await this.db();
    const tx = db.transaction(STORE_NAME, "readwrite");
    const os = tx.objectStore(STORE_NAME);
    const id = recordId(packet);
    const existing = await req<unknown>(os.get(id));
    if (existing) return false;
    os.put({ id, packet, receivedAtS } satisfies StoredRecord);
    await done(tx);
    return true;
  }

  async list(query: ListQuery = {}): Promise<StoredRecord[]> {
    const db = await this.db();
    const all = await req<StoredRecord[]>(db.transaction(STORE_NAME).objectStore(STORE_NAME).getAll());
    return all.filter((r) => matches(r, query)).sort(compareRecords);
  }

  async clear(): Promise<void> {
    const db = await this.db();
    const tx = db.transaction(STORE_NAME, "readwrite");
    tx.objectStore(STORE_NAME).clear();
    await done(tx);
  }
}

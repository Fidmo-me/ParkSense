// AI-DRAFT: review and understand before use (rule A3.3).
//
// Keeps the two data sources apart, whatever the UI shows at the moment:
//  - real packets (BLE) always go to the real store, even while a simulation is shown;
//  - synthetic packets go only to a throw-away store that exists while the simulation runs.
import type { Packet } from "./proto.ts";
import { MemoryStore } from "./store.ts";
import type { EventStore } from "./store.ts";

export class DataSources {
  private real: EventStore;
  private synthetic: EventStore | null = null;

  constructor(real: EventStore) {
    this.real = real;
  }

  get simulating(): boolean {
    return this.synthetic !== null;
  }

  /** The store the UI displays: the synthetic one during a simulation, the real one otherwise. */
  get shown(): EventStore {
    return this.synthetic ?? this.real;
  }

  /** Swap the real backend (e.g. memory -> IndexedDB once it is available). */
  setReal(store: EventStore): void {
    this.real = store;
  }

  /** Starts a simulation with an empty synthetic store and returns that store. */
  startSimulation(): EventStore {
    this.synthetic = new MemoryStore();
    return this.synthetic;
  }

  /** Ends the simulation. Its synthetic records are discarded. */
  stopSimulation(): void {
    this.synthetic = null;
  }

  addReal(packet: Packet, receivedAtS?: number): Promise<boolean> {
    return this.real.add(packet, receivedAtS);
  }

  /** Returns false (and stores nothing) if no simulation is running, e.g. a late timer tick. */
  async addSynthetic(packet: Packet, receivedAtS?: number): Promise<boolean> {
    if (!this.synthetic) return false;
    return this.synthetic.add(packet, receivedAtS);
  }
}

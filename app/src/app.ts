// AI-DRAFT: review and understand before use (rule A3.3).
//
// Plain-DOM UI. NOT covered by automated tests (needs a browser). The app only DISPLAYS data and controls nothing.
// Two data sources are kept strictly apart:
//  - real mode: records come from BLE and are saved in IndexedDB (IdbStore), falling back to memory if unavailable;
//  - simulation mode: SYNTHETIC records live only in a throw-away MemoryStore and are never saved.
import { connectBle, isWebBluetoothAvailable } from "./ble.ts";
import type { BleConnection } from "./ble.ts";
import { lineChartSvg } from "./chart.ts";
import { toCsv } from "./export.ts";
import { packetDetails, packetTitle, recordTime, untimedNote } from "./format.ts";
import { PacketType, decode } from "./proto.ts";
import { SYNTHETIC_LABEL, simulateHistoryBytes, startLiveSimulation } from "./simulator.ts";
import { IdbStore } from "./store-idb.ts";
import { MemoryStore, newestFirst } from "./store.ts";
import type { EventStore } from "./store.ts";
import { dailyEvents } from "./trends.ts";

const doc = (globalThis as any).document;
const $ = (id: string): any => doc.getElementById(id);

const LOG_LIMIT = 200;
const nowS = (): number => Math.floor(Date.now() / 1000);
const localTime = (unixS: number): string => new Date(unixS * 1000).toLocaleString("ru-RU");
const tzOffsetMin = (): number => -new Date().getTimezoneOffset();

let realStore: EventStore = new MemoryStore();
let store: EventStore = realStore;
let simulating = false;
let stopLive: (() => void) | null = null;
let ble: BleConnection | null = null;

async function initRealStore(): Promise<void> {
  try {
    if ((globalThis as any).indexedDB) {
      const idb = new IdbStore();
      await idb.list(); // probe
      realStore = idb;
    }
  } catch {
    setStatus("IndexedDB недоступен: данные хранятся только до закрытия страницы");
  }
  store = realStore;
}

function setStatus(text: string): void {
  $("status").textContent = text;
}

async function ingest(bytes: Uint8Array): Promise<void> {
  const r = decode(bytes);
  if (!r.ok) {
    setStatus(`Отброшен некорректный пакет (${r.error})`);
    return;
  }
  await store.add(r.packet, nowS());
  await render();
}

async function render(): Promise<void> {
  $("sim-banner").hidden = !simulating;
  $("sim-banner").textContent = simulating ? SYNTHETIC_LABEL : "";
  $("btn-simulate").textContent = simulating ? "Остановить симуляцию" : "Симуляция";
  $("btn-connect").textContent = ble ? "Отключить" : "Подключить";

  const records = await store.list();
  const packets = records.map((r) => r.packet);

  // Charts: descriptive daily counts only (no trend rule, see trends.ts)
  const agg = dailyEvents(packets, tzOffsetMin());
  const charts = [
    { title: "Эпизоды застывания за день", unit: "шт.", get: (a: (typeof agg)[number]) => a.fogEpisodes },
    { title: "Суммарная длительность застываний за день", unit: "с", get: (a: (typeof agg)[number]) => a.fogTotalS },
    { title: "Срабатывания детектора падений за день (с отменёнными)", unit: "шт.", get: (a: (typeof agg)[number]) => a.falls },
  ];
  $("charts").innerHTML = charts
    .map((c) => `<figure>${lineChartSvg({ title: c.title, unit: c.unit, points: agg.map((a) => ({ label: a.day.slice(5), value: c.get(a) })) })}</figure>`)
    .join("");
  const note = untimedNote(packets);
  $("untimed").hidden = note === "";
  $("untimed").textContent = note;

  // Log (newest first). Text is set with textContent, never innerHTML.
  const list = $("log");
  list.textContent = "";
  const shown = newestFirst(records, LOG_LIMIT);
  for (const rec of shown) {
    const li = doc.createElement("li");
    li.className = rec.packet.type === PacketType.FALL_EVENT ? "fall" : "";
    const time = doc.createElement("time");
    time.textContent = recordTime(rec, localTime);
    const title = doc.createElement("strong");
    title.textContent = packetTitle(rec.packet.type);
    const details = doc.createElement("span");
    details.textContent = packetDetails(rec.packet);
    li.append(time, title, details);
    list.append(li);
  }
  $("log-empty").hidden = shown.length > 0;
  $("log-count").textContent = `Записей: ${records.length}`;
}

async function toggleSimulation(): Promise<void> {
  if (simulating) {
    stopLive?.();
    stopLive = null;
    simulating = false;
    store = realStore;
    setStatus("Симуляция остановлена");
  } else {
    stopLive = null;
    simulating = true;
    store = new MemoryStore(); // synthetic data never touches the real store
    for (const b of simulateHistoryBytes({ endS: nowS(), days: 21 })) {
      const r = decode(b);
      if (r.ok) await store.add(r.packet, nowS());
    }
    stopLive = startLiveSimulation((b) => void ingest(b), { intervalMs: 3000 });
    setStatus("Идёт симуляция");
  }
  await render();
}

async function toggleConnect(): Promise<void> {
  if (ble) {
    ble.disconnect();
    return;
  }
  if (!isWebBluetoothAvailable()) {
    setStatus("Web Bluetooth недоступен в этом браузере (нужен Chrome и https или localhost)");
    return;
  }
  if (simulating) await toggleSimulation();
  try {
    setStatus("Подключение...");
    ble = await connectBle({
      onPacket: (p) => void store.add(p, nowS()).then(render),
      onInvalid: (e) => setStatus(`Отброшен некорректный пакет (${e})`),
      onDisconnected: () => {
        ble = null;
        setStatus("Устройство отключено");
        void render();
      },
    });
    setStatus(`Подключено: ${ble.deviceName}`);
  } catch (e) {
    ble = null;
    setStatus(`Не удалось подключиться: ${(e as Error).message}`);
  }
  await render();
}

async function exportCsv(): Promise<void> {
  const packets = (await store.list()).map((r) => r.packet);
  const prefix = simulating ? "synthetic-" : "";
  const blob = new Blob([toCsv(packets)], { type: "text/csv;charset=utf-8" });
  const a = doc.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = `${prefix}parksense-${new Date().toISOString().slice(0, 10)}.csv`;
  a.click();
  URL.revokeObjectURL(a.href);
}

async function main(): Promise<void> {
  $("btn-connect").addEventListener("click", () => void toggleConnect());
  $("btn-simulate").addEventListener("click", () => void toggleSimulation());
  $("btn-csv").addEventListener("click", () => void exportCsv());
  await initRealStore();
  await render();
  if ("serviceWorker" in (globalThis as any).navigator) {
    (globalThis as any).navigator.serviceWorker.register("./sw.js").catch(() => setStatus("Офлайн-кэш не включён"));
  }
}

void main();

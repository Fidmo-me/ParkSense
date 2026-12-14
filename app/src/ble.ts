// AI-DRAFT: review and understand before use (rule A3.3).
//
// Thin Web Bluetooth wrapper. NOT TESTABLE OFFLINE and NOT verified on real hardware:
// it needs a browser with Web Bluetooth (Chrome on Android/desktop, secure context: https or localhost),
// a user gesture, and the real firmware. Nothing here proves that the BLE link works.
//
// OPEN QUESTIONS to agree with the firmware (firmware/core/PROTOCOL.md is the intended place):
//  - The UUIDs below are PLACEHOLDERS, not agreed with anyone.
//  - One 22-byte packet per notification is assumed. The default ATT MTU of 23 bytes leaves only 20 bytes
//    of notification payload, so either MTU negotiation must give >= 25, or the firmware must split
//    packets and this side must reassemble them. [НЕ ПРОВЕРЕНО] whether Chrome negotiates a larger MTU here.
//  - History readout (journal) and time sync are not implemented. The app only displays data.
import { decode } from "./proto.ts";
import type { DecodeError, Packet } from "./proto.ts";

// ----- PLACEHOLDER UUIDs: replace after agreeing with the firmware -----
export const SERVICE_UUID = "ffffffff-0000-4000-8000-00000000a001"; // PLACEHOLDER
export const EVENT_CHAR_UUID = "ffffffff-0000-4000-8000-00000000a002"; // PLACEHOLDER (notify, one 22-byte packet)
// -----------------------------------------------------------------------

export interface BleHandlers {
  onPacket(packet: Packet): void;
  /** Called for a notification that failed strict validation (length/version/type/crc). */
  onInvalid?(error: DecodeError): void;
  onDisconnected?(): void;
}

export interface BleConnection {
  deviceName: string;
  disconnect(): void;
}

export function isWebBluetoothAvailable(): boolean {
  return typeof (globalThis as any).navigator !== "undefined" && "bluetooth" in (globalThis as any).navigator;
}

/** Must be called from a user gesture (button click). Throws if the user cancels or the link fails. */
export async function connectBle(handlers: BleHandlers): Promise<BleConnection> {
  const bt = (globalThis as any).navigator?.bluetooth;
  if (!bt) throw new Error("Web Bluetooth недоступен в этом браузере");
  const device = await bt.requestDevice({ filters: [{ services: [SERVICE_UUID] }] });
  device.addEventListener("gattserverdisconnected", () => handlers.onDisconnected?.());
  const server = await device.gatt.connect();
  const service = await server.getPrimaryService(SERVICE_UUID);
  const ch = await service.getCharacteristic(EVENT_CHAR_UUID);
  ch.addEventListener("characteristicvaluechanged", (ev: any) => {
    const dv: DataView = ev.target.value;
    const bytes = new Uint8Array(dv.buffer, dv.byteOffset, dv.byteLength);
    const r = decode(bytes);
    if (r.ok) handlers.onPacket(r.packet);
    else handlers.onInvalid?.(r.error);
  });
  await ch.startNotifications();
  return {
    deviceName: device.name ?? "устройство",
    disconnect: () => device.gatt.disconnect(),
  };
}

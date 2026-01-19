import { invoke } from '@tauri-apps/api/core';

export interface DeviceInfo {
  vendor_id: number;
  product_id: number;
  bus: number;
  address: number;
  name: string;
  manufacturer: string | null;
  product: string | null;
  serial: string | null;
  is_hid: boolean;
  id: string;
}

export interface ConnectionStatus {
  status: 'disconnected' | 'connecting' | 'connected' | 'reconnecting' | 'error';
  device?: string;
  device_type?: string;
  attempt?: number;
  message?: string;
}

export interface ConnectionSettings {
  host: string;
  port: number;
  sensitivity: number;
  invert_y: boolean;
  auto_reconnect: boolean;
  reconnect_delay_ms: number;
  host_history: string[];
  hide_on_close: boolean;
  start_minimized: boolean;
}

export interface DiscoveredServer {
  name: string;
  host: string;
  port: number;
}

export async function listDevices(host: string, port: number): Promise<DeviceInfo[]> {
  return invoke<DeviceInfo[]>('list_devices', { host, port });
}

export async function testConnection(host: string, port: number): Promise<boolean> {
  return invoke<boolean>('test_connection', { host, port });
}

export async function getConnectionStatus(): Promise<ConnectionStatus> {
  return invoke<ConnectionStatus>('get_connection_status');
}

export async function getSettings(): Promise<ConnectionSettings> {
  return invoke<ConnectionSettings>('get_settings');
}

export async function getDiscoveredServers(): Promise<DiscoveredServer[]> {
  return invoke<DiscoveredServer[]>('get_discovered_servers');
}

export async function updateSettings(settings: ConnectionSettings): Promise<void> {
  return invoke<void>('update_settings', { settings });
}

export async function connectDevice(bus: number, address: number): Promise<void> {
  return invoke<void>('connect_device', { bus, address });
}

export async function connectDeviceById(vendorId: number, productId: number): Promise<void> {
  return invoke<void>('connect_device_by_id', { vendorId, productId });
}

export async function disconnectDevice(): Promise<void> {
  return invoke<void>('disconnect_device');
}

export async function startAutoConnect(): Promise<void> {
  return invoke<void>('start_auto_connect');
}

export async function updateMouseSettings(sensitivity: number, invertY: boolean): Promise<void> {
  return invoke<void>('update_mouse_settings', { sensitivity, invertY });
}

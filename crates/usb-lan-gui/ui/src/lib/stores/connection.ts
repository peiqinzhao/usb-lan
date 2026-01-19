import { writable, derived } from 'svelte/store';
import type { ConnectionStatus, ConnectionSettings, DeviceInfo } from '../api/tauri';

// Connection status store
export const connectionStatus = writable<ConnectionStatus>({ status: 'disconnected' });

// Derived store for checking if connected
export const isConnected = derived(
  connectionStatus,
  $status => $status.status === 'connected'
);

// Derived store for checking if busy (connecting/reconnecting)
export const isBusy = derived(
  connectionStatus,
  $status => $status.status === 'connecting' || $status.status === 'reconnecting'
);

// Connection settings store
export const settings = writable<ConnectionSettings>({
  host: '',
  port: 7878,
  sensitivity: 1.0,
  invert_y: false,
  auto_reconnect: true,
  reconnect_delay_ms: 1000,
  host_history: [],
  hide_on_close: true,
  start_minimized: false,
});

// Device list store
export const devices = writable<DeviceInfo[]>([]);

// Error message store
export const errorMessage = writable<string | null>(null);

// Loading states
export const isLoadingDevices = writable(false);
export const isTestingConnection = writable(false);

// Helper to update status from backend event
export function updateStatusFromEvent(status: ConnectionStatus) {
  connectionStatus.set(status);
}

// Helper to update devices from backend event
export function updateDevicesFromEvent(deviceList: DeviceInfo[]) {
  devices.set(deviceList);
}

// Helper to show error message
export function showError(message: string) {
  errorMessage.set(message);
  // Auto-clear after 5 seconds
  setTimeout(() => {
    errorMessage.update(current => current === message ? null : current);
  }, 5000);
}

// Helper to clear error
export function clearError() {
  errorMessage.set(null);
}

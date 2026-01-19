<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';

  import ServerSettings from './lib/components/ServerSettings.svelte';
  import ConnectionStatus from './lib/components/ConnectionStatus.svelte';
  import DeviceList from './lib/components/DeviceList.svelte';
  import Settings from './lib/components/Settings.svelte';

  import {
    errorMessage,
    clearError,
    updateStatusFromEvent,
    updateDevicesFromEvent,
    settings,
  } from './lib/stores/connection';
  import {
    getSettings,
    getConnectionStatus,
    startAutoConnect,
    disconnectDevice,
  } from './lib/api/tauri';
  import type { ConnectionStatus as ConnectionStatusType, DeviceInfo } from './lib/api/tauri';

  let unlisteners: UnlistenFn[] = [];

  onMount(async () => {
    // Load initial state from backend
    try {
      const savedSettings = await getSettings();
      $settings = savedSettings;
    } catch (e) {
      console.error('Failed to load settings:', e);
    }

    try {
      const status = await getConnectionStatus();
      updateStatusFromEvent(status);
    } catch (e) {
      console.error('Failed to get connection status:', e);
    }

    // Listen for backend events
    const statusUnlisten = await listen<ConnectionStatusType>('connection-status', (event) => {
      updateStatusFromEvent(event.payload);
    });
    unlisteners.push(statusUnlisten);

    const devicesUnlisten = await listen<DeviceInfo[]>('devices-updated', (event) => {
      updateDevicesFromEvent(event.payload);
    });
    unlisteners.push(devicesUnlisten);

    const errorUnlisten = await listen<string>('error', (event) => {
      $errorMessage = event.payload;
    });
    unlisteners.push(errorUnlisten);

    // Listen for tray events
    const trayConnectUnlisten = await listen('tray-connect', () => {
      // Could show a device picker or auto-connect
    });
    unlisteners.push(trayConnectUnlisten);

    const trayDisconnectUnlisten = await listen('tray-disconnect', async () => {
      try {
        await disconnectDevice();
      } catch (e) {
        console.error('Disconnect error:', e);
      }
    });
    unlisteners.push(trayDisconnectUnlisten);

    const trayAutoConnectUnlisten = await listen('tray-auto-connect', async () => {
      try {
        await startAutoConnect();
      } catch (e) {
        console.error('Auto-connect error:', e);
      }
    });
    unlisteners.push(trayAutoConnectUnlisten);
  });

  onDestroy(() => {
    unlisteners.forEach((unlisten) => unlisten());
  });
</script>

<main>
  <header class="header">
    <h1>USB-LAN</h1>
  </header>

  {#if $errorMessage}
    <div class="message error">
      {$errorMessage}
      <button
        class="close-btn"
        on:click={clearError}
        aria-label="Close"
      >
        &times;
      </button>
    </div>
  {/if}

  <ConnectionStatus />
  <ServerSettings />
  <DeviceList />
  <Settings />
</main>

<style>
  main {
    display: flex;
    flex-direction: column;
    gap: 0;
  }

  .message {
    position: relative;
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  .close-btn {
    background: none;
    border: none;
    font-size: 1.25rem;
    cursor: pointer;
    padding: 0 0.25rem;
    opacity: 0.5;
  }

  .close-btn:hover {
    opacity: 1;
  }
</style>

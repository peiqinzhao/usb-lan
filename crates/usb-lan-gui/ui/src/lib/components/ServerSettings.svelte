<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { settings, isTestingConnection, showError } from '../stores/connection';
  import { testConnection, updateSettings, getSettings, getDiscoveredServers, type DiscoveredServer } from '../api/tauri';

  let host = $settings.host;
  let port = $settings.port;
  let testResult: 'success' | 'error' | null = null;
  let discoveredServers: DiscoveredServer[] = [];
  let discoveryInterval: ReturnType<typeof setInterval> | null = null;

  // Sync with settings changes (e.g., after successful test adds to history)
  $: hostHistory = $settings.host_history || [];

  onMount(() => {
    // Poll for discovered servers
    refreshDiscoveredServers();
    discoveryInterval = setInterval(refreshDiscoveredServers, 2000);
  });

  onDestroy(() => {
    if (discoveryInterval) {
      clearInterval(discoveryInterval);
    }
  });

  async function refreshDiscoveredServers() {
    try {
      discoveredServers = await getDiscoveredServers();
    } catch (e) {
      // Silently ignore discovery errors
    }
  }

  async function handleTestConnection() {
    if (!host) {
      showError('Please enter a host address');
      return;
    }

    $isTestingConnection = true;
    testResult = null;

    try {
      const success = await testConnection(host, port);
      testResult = success ? 'success' : 'error';

      // Reload settings to get updated history, then save host/port back
      if (success) {
        const updatedSettings = await getSettings();
        $settings = { ...updatedSettings, host, port };
        await updateSettings($settings);
      }
    } catch (e) {
      testResult = 'error';
      showError(`Connection failed: ${e}`);
    } finally {
      $isTestingConnection = false;
    }
  }

  function handleHostChange() {
    testResult = null;
  }

  function selectServer(server: DiscoveredServer) {
    host = server.host;
    port = server.port;
    testResult = null;
  }
</script>

<div class="card">
  <h2>Server Connection</h2>

  {#if discoveredServers.length > 0}
    <div class="discovered-servers">
      <label>Discovered Servers</label>
      <div class="server-list">
        {#each discoveredServers as server}
          <button
            class="server-item"
            class:selected={host === server.host && port === server.port}
            on:click={() => selectServer(server)}
          >
            <span class="server-name">{server.name}</span>
            <span class="server-addr">{server.host}:{server.port}</span>
          </button>
        {/each}
      </div>
    </div>
  {/if}

  <div class="form-row">
    <div class="form-group" style="flex: 3">
      <label for="host">Host</label>
      <input
        id="host"
        type="text"
        bind:value={host}
        on:input={handleHostChange}
        placeholder="192.168.1.100"
        list="host-history"
      />
      <datalist id="host-history">
        {#each hostHistory as h}
          <option value={h}>{h}</option>
        {/each}
      </datalist>
    </div>
    <div class="form-group" style="flex: 1">
      <label for="port">Port</label>
      <input
        id="port"
        type="number"
        bind:value={port}
        on:input={handleHostChange}
        min="1"
        max="65535"
      />
    </div>
  </div>

  <div class="btn-row">
    <button
      class="secondary"
      on:click={handleTestConnection}
      disabled={$isTestingConnection || !host}
    >
      {$isTestingConnection ? 'Testing...' : 'Test Connection'}
    </button>

    {#if testResult === 'success'}
      <span class="message success" style="margin: 0; padding: 0.5rem;">Connected!</span>
    {:else if testResult === 'error'}
      <span class="message error" style="margin: 0; padding: 0.5rem;">Failed</span>
    {/if}
  </div>
</div>

<style>
  .discovered-servers {
    margin-bottom: 1rem;
  }

  .discovered-servers label {
    display: block;
    font-size: 0.875rem;
    font-weight: 500;
    margin-bottom: 0.5rem;
    color: #374151;
  }

  .server-list {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .server-item {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 0.75rem 1rem;
    border: 1px solid #e5e7eb;
    border-radius: 0.5rem;
    background: #f9fafb;
    cursor: pointer;
    transition: all 0.15s ease;
    text-align: left;
  }

  .server-item:hover {
    border-color: #3b82f6;
    background: #eff6ff;
  }

  .server-item.selected {
    border-color: #3b82f6;
    background: #dbeafe;
  }

  .server-name {
    font-weight: 500;
    color: #111827;
  }

  .server-addr {
    font-size: 0.875rem;
    color: #6b7280;
    font-family: monospace;
  }

  @media (prefers-color-scheme: dark) {
    .discovered-servers label {
      color: #d1d5db;
    }

    .server-item {
      border-color: #374151;
      background: #1f2937;
    }

    .server-item:hover {
      border-color: #3b82f6;
      background: #1e3a5f;
    }

    .server-item.selected {
      border-color: #3b82f6;
      background: #1e3a5f;
    }

    .server-name {
      color: #f3f4f6;
    }

    .server-addr {
      color: #9ca3af;
    }
  }
</style>

<script lang="ts">
  import { connectionStatus, isConnected, isBusy } from '../stores/connection';
  import { disconnectDevice } from '../api/tauri';

  function getStatusText(status: typeof $connectionStatus): string {
    switch (status.status) {
      case 'disconnected':
        return 'Disconnected';
      case 'connecting':
        return `Connecting to ${status.device || 'device'}...`;
      case 'connected':
        return `Connected: ${status.device} (${status.device_type})`;
      case 'reconnecting':
        return `Reconnecting to ${status.device} (attempt ${status.attempt})...`;
      case 'error':
        return `Error: ${status.message}`;
      default:
        return 'Unknown';
    }
  }

  async function handleDisconnect() {
    try {
      await disconnectDevice();
    } catch (e) {
      console.error('Disconnect error:', e);
    }
  }
</script>

<div class="card">
  <div class="status-header">
    <h2>Status</h2>
    <span class="status-badge {$connectionStatus.status}">
      <span class="status-dot {$connectionStatus.status}"></span>
      {getStatusText($connectionStatus)}
    </span>
  </div>

  {#if $isConnected || $isBusy}
    <div class="btn-row">
      <button class="danger" on:click={handleDisconnect}>
        Disconnect
      </button>
    </div>
  {/if}
</div>

<style>
  .status-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .status-header h2 {
    margin: 0;
  }
</style>

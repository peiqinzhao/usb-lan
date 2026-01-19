<script lang="ts">
  import {
    devices,
    settings,
    isLoadingDevices,
    isConnected,
    isBusy,
    showError,
  } from '../stores/connection';
  import {
    listDevices,
    connectDevice,
    connectDeviceById,
    startAutoConnect,
  } from '../api/tauri';

  async function handleRefresh() {
    if (!$settings.host) {
      showError('Please configure server connection first');
      return;
    }

    $isLoadingDevices = true;
    try {
      const deviceList = await listDevices($settings.host, $settings.port);
      $devices = deviceList;
    } catch (e) {
      showError(`Failed to list devices: ${e}`);
    } finally {
      $isLoadingDevices = false;
    }
  }

  async function handleConnect(device: typeof $devices[0]) {
    try {
      // Use vendor:product for stable connection across hotplug
      await connectDeviceById(device.vendor_id, device.product_id);
    } catch (e) {
      showError(`Failed to connect: ${e}`);
    }
  }

  async function handleAutoConnect() {
    try {
      await startAutoConnect();
    } catch (e) {
      showError(`Auto-connect failed: ${e}`);
    }
  }

  function formatVendorProduct(vendorId: number, productId: number): string {
    return `${vendorId.toString(16).padStart(4, '0')}:${productId.toString(16).padStart(4, '0')}`;
  }

  $: hidDevices = $devices.filter((d) => d.is_hid);
  $: otherDevices = $devices.filter((d) => !d.is_hid);
</script>

<div class="card">
  <div class="device-header">
    <h2>Devices</h2>
    <div class="btn-row" style="margin: 0">
      <button
        class="secondary"
        on:click={handleRefresh}
        disabled={$isLoadingDevices || !$settings.host}
      >
        {$isLoadingDevices ? 'Loading...' : 'Refresh'}
      </button>
      {#if hidDevices.length > 0}
        <button
          class="success"
          on:click={handleAutoConnect}
          disabled={$isConnected || $isBusy}
        >
          Auto-Connect All
        </button>
      {/if}
    </div>
  </div>

  {#if $devices.length === 0}
    <div class="empty-state">
      {#if !$settings.host}
        Configure server connection and click Refresh
      {:else}
        No devices found. Click Refresh to scan.
      {/if}
    </div>
  {:else}
    {#if hidDevices.length > 0}
      <h3>HID Devices</h3>
      <ul class="device-list">
        {#each hidDevices as device}
          <li class="device-item">
            <div class="device-info">
              <span class="device-name">
                {device.name}
                <span class="device-badge">HID</span>
              </span>
              <div class="device-details">
                {formatVendorProduct(device.vendor_id, device.product_id)} &middot;
                Bus {device.bus}, Addr {device.address}
                {#if device.manufacturer}
                  &middot; {device.manufacturer}
                {/if}
              </div>
            </div>
            <button
              class="primary"
              on:click={() => handleConnect(device)}
              disabled={$isConnected || $isBusy}
            >
              Connect
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    {#if otherDevices.length > 0}
      <h3 style="margin-top: 1rem">Other Devices</h3>
      <ul class="device-list">
        {#each otherDevices as device}
          <li class="device-item">
            <div class="device-info">
              <span class="device-name">{device.name}</span>
              <div class="device-details">
                {formatVendorProduct(device.vendor_id, device.product_id)} &middot;
                Bus {device.bus}, Addr {device.address}
              </div>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</div>

<style>
  .device-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 1rem;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .device-header h2 {
    margin: 0;
  }

  h3 {
    font-size: 0.875rem;
    color: #6b7280;
    margin-bottom: 0.5rem;
  }
</style>

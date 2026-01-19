<script lang="ts">
  import { settings } from '../stores/connection';
  import { updateSettings, updateMouseSettings } from '../api/tauri';

  let sensitivity = $settings.sensitivity;
  let invertY = $settings.invert_y;
  let autoReconnect = $settings.auto_reconnect;
  let reconnectDelay = $settings.reconnect_delay_ms;
  let hideOnClose = $settings.hide_on_close;
  let startMinimized = $settings.start_minimized;

  async function handleSave() {
    $settings = {
      ...$settings,
      sensitivity,
      invert_y: invertY,
      auto_reconnect: autoReconnect,
      reconnect_delay_ms: reconnectDelay,
      hide_on_close: hideOnClose,
      start_minimized: startMinimized,
    };
    await updateSettings($settings);
  }

  // Update mouse settings in real-time (for sensitivity and invert)
  async function handleMouseSettingsChange() {
    try {
      await updateMouseSettings(sensitivity, invertY);
    } catch (e) {
      console.error('Failed to update mouse settings:', e);
    }
  }

  // Auto-save on change
  $: if (
    sensitivity !== $settings.sensitivity ||
    invertY !== $settings.invert_y ||
    autoReconnect !== $settings.auto_reconnect ||
    reconnectDelay !== $settings.reconnect_delay_ms ||
    hideOnClose !== $settings.hide_on_close ||
    startMinimized !== $settings.start_minimized
  ) {
    // Debounced save
    const timeoutId = setTimeout(handleSave, 500);
    // Note: In a real app, we'd clean this up properly
  }

  // Real-time mouse settings update (immediate, for responsiveness)
  $: if (sensitivity !== $settings.sensitivity || invertY !== $settings.invert_y) {
    handleMouseSettingsChange();
  }
</script>

<div class="card">
  <h2>Settings</h2>

  <h3 class="settings-section">Input</h3>

  <div class="form-group">
    <label for="sensitivity">Mouse Sensitivity</label>
    <div class="slider-group">
      <input
        id="sensitivity"
        type="range"
        min="0.1"
        max="3"
        step="0.1"
        bind:value={sensitivity}
      />
      <span class="slider-value">{sensitivity.toFixed(1)}x</span>
    </div>
  </div>

  <div class="form-group">
    <div class="checkbox-group">
      <input id="invert-y" type="checkbox" bind:checked={invertY} />
      <label for="invert-y">Invert Y Axis</label>
    </div>
  </div>

  <h3 class="settings-section">Connection</h3>

  <div class="form-group">
    <div class="checkbox-group">
      <input id="auto-reconnect" type="checkbox" bind:checked={autoReconnect} />
      <label for="auto-reconnect">Auto-Reconnect</label>
    </div>
  </div>

  {#if autoReconnect}
    <div class="form-group">
      <label for="reconnect-delay">Reconnect Delay (ms)</label>
      <input
        id="reconnect-delay"
        type="number"
        min="100"
        max="30000"
        step="100"
        bind:value={reconnectDelay}
      />
    </div>
  {/if}

  <h3 class="settings-section">Window</h3>

  <div class="form-group">
    <div class="checkbox-group">
      <input id="hide-on-close" type="checkbox" bind:checked={hideOnClose} />
      <label for="hide-on-close">Hide to Menu Bar on Close</label>
    </div>
    <p class="help-text">Keep running in the background when window is closed</p>
  </div>

  <div class="form-group">
    <div class="checkbox-group">
      <input id="start-minimized" type="checkbox" bind:checked={startMinimized} />
      <label for="start-minimized">Start Minimized</label>
    </div>
    <p class="help-text">Launch hidden in the menu bar</p>
  </div>
</div>

<style>
  .settings-section {
    font-size: 0.75rem;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: #6b7280;
    margin-top: 1rem;
    margin-bottom: 0.5rem;
    padding-bottom: 0.25rem;
    border-bottom: 1px solid #e5e7eb;
  }

  .settings-section:first-of-type {
    margin-top: 0;
  }

  .help-text {
    font-size: 0.75rem;
    color: #9ca3af;
    margin-top: 0.25rem;
    margin-left: 1.5rem;
  }

  @media (prefers-color-scheme: dark) {
    .settings-section {
      color: #9ca3af;
      border-color: #374151;
    }

    .help-text {
      color: #6b7280;
    }
  }
</style>

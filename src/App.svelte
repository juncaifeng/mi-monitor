<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import MiniBar from "./lib/MiniBar.svelte";
  import Panel from "./lib/Panel.svelte";
  import type { Dashboard } from "./lib/types";

  const isPanel = getCurrentWindow().label === "panel";

  let dashboard = $state<Dashboard | null>(null);
  let view = $state<"main" | "settings">("main");

  onMount(() => {
    invoke<Dashboard>("get_dashboard").then((d) => (dashboard = d));
    const unUpdate = listen<Dashboard>("dashboard-update", (e) => {
      dashboard = e.payload;
    });
    const unSettings = isPanel
      ? listen("open-settings", () => {
          view = "settings";
        })
      : Promise.resolve(() => {});
    return () => {
      unUpdate.then((f) => f());
      unSettings.then((f) => f());
    };
  });

  async function expand() {
    await invoke("show_panel");
  }

  async function collapse() {
    view = "main";
    await invoke("hide_panel");
  }
</script>

<div class="root">
  {#if isPanel}
    <Panel {dashboard} bind:view oncollapse={collapse} />
  {:else}
    <MiniBar {dashboard} onexpand={expand} />
  {/if}
</div>

<style>
  .root {
    width: 320px;
    height: 100vh;
    border-radius: 12px;
    overflow: hidden;
    background: rgba(26, 26, 25, 0.97);
    border: 1px solid var(--line);
    box-shadow: 0 8px 28px rgba(0, 0, 0, 0.55);
  }
</style>

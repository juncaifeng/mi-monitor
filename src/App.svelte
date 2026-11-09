<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { invoke } from "@tauri-apps/api/core";
  import MiniBar from "./lib/MiniBar.svelte";
  import Panel from "./lib/Panel.svelte";
  import type { Dashboard } from "./lib/types";

  let dashboard = $state<Dashboard | null>(null);
  let expanded = $state(false);
  let view = $state<"main" | "settings">("main");

  onMount(() => {
    invoke<Dashboard>("get_dashboard").then((d) => (dashboard = d));
    const unUpdate = listen<Dashboard>("dashboard-update", (e) => {
      dashboard = e.payload;
    });
    const unSettings = listen("open-settings", () => {
      expanded = true;
      view = "settings";
    });
    return () => {
      unUpdate.then((f) => f());
      unSettings.then((f) => f());
    };
  });

  async function expand() {
    expanded = true;
    await invoke("set_expanded", { open: true });
  }

  async function collapse() {
    expanded = false;
    view = "main";
    await invoke("set_expanded", { open: false });
  }
</script>

<div class="root">
  {#if !expanded}
    <MiniBar {dashboard} onexpand={expand} />
  {:else}
    <Panel {dashboard} bind:view oncollapse={collapse} />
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

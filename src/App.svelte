<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import {
    isPermissionGranted,
    requestPermission,
  } from "@tauri-apps/plugin-notification";
  import MiniBar from "./lib/MiniBar.svelte";
  import Panel from "./lib/Panel.svelte";
  import ChatIsland from "./lib/ChatIsland.svelte";
  import type { Dashboard } from "./lib/types";

  const isAndroid = /Android/i.test(navigator.userAgent);
  const windowLabel = getCurrentWindow().label;
  const isChatWindow = windowLabel === "chat";
  const isPanel = windowLabel === "panel" || isAndroid;

  let dashboard = $state<Dashboard | null>(null);
  let view = $state<"main" | "settings" | "chat">("main");

  onMount(() => {
    if (isAndroid) {
      isPermissionGranted()
        .then((granted) => {
          if (!granted) requestPermission();
        })
        .catch(() => {});
    }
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
    if (!isAndroid) await invoke("hide_panel");
  }
</script>

<div class="root" class:android={isAndroid} class:chat-root={isChatWindow}>
  {#if isChatWindow}
    <ChatIsland mode="standalone" onclose={() => invoke("hide_chat")} />
  {:else if isPanel}
    <Panel {dashboard} bind:view oncollapse={collapse} showCollapse={!isAndroid} />
  {:else}
    <MiniBar {dashboard} onexpand={expand} />
  {/if}
</div>

<style>
  .root.chat-root {
    width: 100%;
    height: 100vh;
    border-radius: 0;
    border: none;
    box-shadow: none;
    background: #1a1a19;
  }

  .root.android {
    width: 100%;
    height: 100vh;
    border-radius: 0;
    border: none;
    box-shadow: none;
    background: #1a1a19;
    box-sizing: border-box;
    /* Plain fallbacks first: guaranteed even if env() is unsupported. */
    padding-top: 36px;
    padding-bottom: 24px;
  }

  @supports (padding-top: env(safe-area-inset-top)) {
    .root.android {
      padding-top: max(env(safe-area-inset-top), 36px);
      padding-bottom: max(env(safe-area-inset-bottom), 24px);
    }
  }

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

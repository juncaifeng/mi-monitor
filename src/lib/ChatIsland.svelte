<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { mountChat } from "../chat/mount";
  import type { AgentAlert } from "../chat/types";
  import type { AppConfig } from "./types";

  let {
    mode,
    initialAlert = null,
    initialSkill = null,
    initialPrompt = null,
    onclose,
    onopenstandalone,
  }: {
    mode: "panel" | "standalone";
    initialAlert?: AgentAlert | null;
    initialSkill?: string | null;
    initialPrompt?: string | null;
    onclose?: () => void;
    onopenstandalone?: () => void;
  } = $props();

  let el: HTMLDivElement;
  let ready = $state(false);

  onMount(() => {
    let unmount: (() => void) | null = null;
    let cancelled = false;

    function mount(agentUrl: string, agentToken: string) {
      if (cancelled || !el) return;
      unmount = mountChat(el, {
        mode,
        agentUrl,
        agentToken,
        initialAlert,
        initialSkill,
        initialPrompt,
        onClose: onclose,
        onOpenStandalone: onopenstandalone,
      });
      ready = true;
    }

    invoke<AppConfig>("get_config")
      .then((cfg) => mount(cfg.agent_url || "http://127.0.0.1:8787", cfg.agent_token || ""))
      .catch(() => mount("http://127.0.0.1:8787", ""));

    return () => {
      cancelled = true;
      unmount?.();
    };
  });
</script>

<div class="chat-root" bind:this={el}>
  {#if !ready}
    <div class="loading">加载对话…</div>
  {/if}
</div>

<style>
  .chat-root {
    height: 100%;
    min-height: 0;
  }

  .loading {
    padding: 24px;
    text-align: center;
    color: var(--ink-3);
    font-size: 11px;
  }
</style>

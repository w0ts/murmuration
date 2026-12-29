<script lang="ts">
  // Copy or download the support report (every log, as JSON, without what is recognised as private): on the Logs tab, the
  // progress view and the error box, so a failing step can be reported from where it failed.
  import { app } from "#web/app.svelte.ts";
  import Icon from "./Icon.svelte";

  let copied = $state(false);
  const failed = (e: unknown) => { app.error = `report: ${e instanceof Error ? e.message : e}`; };
  async function copy() {
    let report: string;
    try { report = await app.report(); }
    catch (e) { failed(e); return; }
    try { await navigator.clipboard.writeText(report); copied = true; setTimeout(() => (copied = false), 2000); }
    catch { app.error = "copy failed; use Download instead"; }
  }
  async function download() {
    try {
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([await app.report()], { type: "application/json" }));
      a.download = `tinkerglass-report-${Date.now()}.json`;
      a.click();
      URL.revokeObjectURL(a.href);
    } catch (e) { failed(e); }
  }
</script>

<span class="row report">
  <button class="small" onclick={copy}><Icon name={copied ? "check" : "copy"} size={16} /> {copied ? "Copied" : "Copy report"}</button>
  <button class="small" onclick={download}><Icon name="download" size={16} /> Download report</button>
</span>

<style>
  .report { gap: 8px; }
</style>

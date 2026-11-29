<script lang="ts">
  import { createMutation, createQuery, useQueryClient } from "@tanstack/svelte-query";
  import { isUnauthorized, rejectionReason } from "../api/client";
  import {
    createPhase,
    deletePhase,
    listPhases,
    phasesQueryKey,
    updatePhase,
    type Goal,
    type Phase,
    type PhaseDraft,
  } from "../api/goals";
  import { formatDay } from "../dates";
  import Button from "./Button.svelte";
  import NoteField from "./NoteField.svelte";
  import TextField from "./TextField.svelte";

  type Props = {
    goal: Goal;
    today: string;
  };

  let { goal, today }: Props = $props();

  const queryClient = useQueryClient();
  const phases = createQuery(() => ({
    queryKey: phasesQueryKey(goal.id),
    queryFn: () => listPhases(goal.id),
  }));

  /** The phase being edited, `"new"` for a new one, or none. */
  let editing = $state<Phase | "new" | null>(null);
  let name = $state("");
  let startsOn = $state("");
  let endsOn = $state("");
  let hours = $state("");
  let hardShare = $state("");
  let focus = $state("");
  let error = $state("");

  function open(phase: Phase | "new") {
    const from = phase === "new" ? null : phase;
    const last = phases.data?.at(-1);
    name = from?.name ?? "";
    startsOn = from?.startsOn ?? "";
    endsOn = from?.endsOn ?? (last ? "" : goal.eventDate);
    hours = from ? String(from.weeklyMinutes / 60) : (last ? String(last.weeklyMinutes / 60) : "");
    hardShare = from ? String(from.hardShare) : (last ? String(last.hardShare) : "20");
    focus = from?.focus ?? "";
    error = "";
    editing = phase;
  }

  function changed() {
    editing = null;
    void queryClient.invalidateQueries({ queryKey: phasesQueryKey(goal.id) });
  }

  const save = createMutation(() => ({
    mutationFn: (draft: PhaseDraft) =>
      editing && editing !== "new" ? updatePhase(editing.id, draft) : createPhase(goal.id, draft),
    onSuccess: changed,
  }));

  const remove = createMutation(() => ({
    mutationFn: (id: string) => deletePhase(id),
    onSuccess: changed,
  }));

  const saveError = $derived.by(() => {
    if (!save.isError || isUnauthorized(save.error)) {
      return "";
    }
    return rejectionReason(save.error) ?? "Couldn't save. Try again.";
  });

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (save.isPending) {
      return;
    }
    const minutes = Math.round(Number(hours.replace(",", ".")) * 60);
    const share = Number(hardShare);
    if (!name.trim()) {
      error = "Name the phase, such as Base or Build.";
    } else if (!startsOn || !endsOn) {
      error = "Pick the first and last day.";
    } else if (endsOn < startsOn) {
      error = "The last day comes after the first.";
    } else if (!Number.isFinite(minutes) || minutes <= 0) {
      error = "Give the hours a week.";
    } else if (!Number.isInteger(share) || share < 0 || share > 100) {
      error = "Give the hard share as a percent from 0 to 100.";
    } else {
      error = "";
      const draft: PhaseDraft = {
        name: name.trim(),
        startsOn,
        endsOn,
        weeklyMinutes: minutes,
        hardShare: share,
      };
      if (focus.trim()) {
        draft.focus = focus.trim();
      }
      save.mutate(draft);
    }
  }

  function clearError() {
    error = "";
    if (save.isError) {
      save.reset();
    }
  }
</script>

<section class="mt-10 grid gap-3" aria-busy={phases.isPending}>
  <div class="flex items-center justify-between">
    <h2 class="text-base font-medium tracking-[0.16em] text-muted uppercase">Phases</h2>
    {#if editing == null}
      <Button variant="outline" onclick={() => open("new")}>Add phase</Button>
    {/if}
  </div>

  {#if editing != null}
    <form
      class="form-enter grid gap-4 rounded-3xl border border-edge bg-field p-5"
      novalidate
      oninput={clearError}
      onsubmit={submit}
    >
      <TextField id="phase-name" label="Name" placeholder="Base, Build, Taper…" bind:value={name} />
      <div class="grid grid-cols-2 gap-3">
        <TextField id="phase-start" label="First day" type="date" mono bind:value={startsOn} />
        <TextField id="phase-end" label="Last day" type="date" max={goal.eventDate} mono bind:value={endsOn} />
      </div>
      <div class="grid grid-cols-2 gap-3">
        <TextField id="phase-hours" label="Hours a week" inputmode="decimal" mono bind:value={hours} />
        <TextField id="phase-hard" label="Hard sessions (%)" inputmode="numeric" mono bind:value={hardShare} />
      </div>
      <NoteField id="phase-focus" label="Focus" placeholder="What this phase is for" bind:value={focus} />
      {#if error || saveError}
        <p class="font-medium" role="alert">{error || saveError}</p>
      {/if}
      <div class="flex flex-wrap gap-2">
        <Button type="submit" variant="accent" disabled={save.isPending}>Save</Button>
        <Button variant="quiet" onclick={() => (editing = null)}>Cancel</Button>
        {#if editing !== "new"}
          {@const phase = editing}
          <Button variant="quiet" disabled={remove.isPending} onclick={() => remove.mutate(phase.id)}>
            Delete
          </Button>
        {/if}
      </div>
    </form>
  {/if}

  {#if phases.isError && phases.data === undefined}
    <p class="font-medium" role="alert">Couldn't load the phases.</p>
  {:else if phases.data && phases.data.length === 0 && editing == null}
    <p class="text-muted">Split the way to the goal into phases, such as base, build and taper.</p>
  {:else if phases.data}
    <ul class="m-0 list-none border-t border-line p-0">
      {#each phases.data as phase (phase.id)}
        {@const now = phase.startsOn <= today && today <= phase.endsOn}
        <li class="border-b border-line">
          <button
            type="button"
            class="-mx-3 grid w-[calc(100%+1.5rem)] cursor-pointer gap-0.5 border-0 bg-transparent px-3 py-3.5 text-left hover:bg-field"
            onclick={() => open(phase)}
          >
            <span class="flex items-baseline gap-3 text-xl font-medium tracking-tight">
              {phase.name}
              {#if now}
                <span class="rounded-full bg-accent px-2.5 text-sm font-semibold text-on-accent">Now</span>
              {/if}
            </span>
            <span class="text-muted">
              {formatDay(phase.startsOn)} – {formatDay(phase.endsOn)} · {phase.weeklyMinutes / 60} h a week ·
              {phase.hardShare} % hard
            </span>
            {#if phase.focus}
              <span class="text-muted">{phase.focus}</span>
            {/if}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

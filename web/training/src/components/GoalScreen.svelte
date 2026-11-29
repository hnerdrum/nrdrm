<script lang="ts">
  import { createMutation, createQuery, useQueryClient } from "@tanstack/svelte-query";
  import { isUnauthorized } from "../api/client";
  import {
    createGoal,
    currentGoal,
    daysBetween,
    deleteGoal,
    formatTarget,
    goalsQueryKey,
    listGoals,
    parseTarget,
    targetPace,
    updateGoal,
    type Goal,
    type GoalDraft,
  } from "../api/goals";
  import { formatDay } from "../dates";
  import { sportLabel } from "../format";
  import Button from "./Button.svelte";
  import NoteField from "./NoteField.svelte";
  import PhaseList from "./PhaseList.svelte";
  import TextField from "./TextField.svelte";

  type Props = {
    today: string;
    onback: () => void;
  };

  let { today, onback }: Props = $props();

  const queryClient = useQueryClient();
  const sports: GoalDraft["sport"][] = ["ski", "run", "ride"];

  const goals = createQuery(() => ({
    queryKey: goalsQueryKey,
    queryFn: listGoals,
  }));

  const goal = $derived(goals.data ? currentGoal(goals.data, today) : null);

  let editing = $state(false);
  let confirming = $state(false);
  let name = $state("");
  let eventDate = $state("");
  let sport = $state<GoalDraft["sport"]>("ski");
  let distanceKm = $state("");
  let target = $state("");
  let note = $state("");
  let error = $state("");

  function openForm(from: Goal | null) {
    name = from?.name ?? "";
    eventDate = from?.eventDate ?? "";
    sport = from?.sport ?? "ski";
    distanceKm = from ? String(from.distance / 1000) : "";
    target = from ? formatTarget(from.targetDuration) : "";
    note = from?.note ?? "";
    error = "";
    confirming = false;
    editing = true;
  }

  const save = createMutation(() => ({
    mutationFn: (draft: GoalDraft) => (goal ? updateGoal(goal.id, draft) : createGoal(draft)),
    onSuccess: () => {
      editing = false;
      void queryClient.invalidateQueries({ queryKey: goalsQueryKey });
    },
  }));

  const remove = createMutation(() => ({
    mutationFn: (id: string) => deleteGoal(id),
    onSuccess: () => {
      editing = false;
      confirming = false;
      void queryClient.invalidateQueries({ queryKey: goalsQueryKey });
    },
  }));

  const saveError = $derived(
    save.isError && !isUnauthorized(save.error) ? "Couldn't save. Try again." : "",
  );

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (save.isPending) {
      return;
    }
    const distance = Math.round(Number(distanceKm.replace(",", ".")) * 1000);
    const seconds = parseTarget(target);
    if (!name.trim()) {
      error = "Name the goal.";
    } else if (!/^\d{4}-\d{2}-\d{2}$/.test(eventDate)) {
      error = "Pick the date of the event.";
    } else if (!Number.isFinite(distance) || distance <= 0) {
      error = "Give the distance in kilometres.";
    } else if (seconds == null) {
      error = "Give the target time as h:mm:ss, such as 3:45:00.";
    } else {
      error = "";
      const draft: GoalDraft = {
        name: name.trim(),
        eventDate,
        sport,
        distance,
        targetDuration: seconds,
      };
      if (note.trim()) {
        draft.note = note.trim();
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

<div class="pb-12">
  <div class="week-enter mx-auto max-w-272">
    <header class="-ml-3 pt-3">
      <Button variant="quiet" onclick={onback}>← Week</Button>
    </header>
    <h1 class="mt-4 text-[clamp(2.5rem,12vw,3rem)] leading-none font-light tracking-tighter">
      Goal
    </h1>

    <div class="mt-6 max-w-lg" aria-busy={goals.isPending}>
      {#if goals.isError && goals.data === undefined}
        <p class="font-medium" role="alert">Couldn't load your goal.</p>
        <div class="mt-4">
          <Button variant="outline" disabled={goals.isFetching} onclick={() => goals.refetch()}>
            Try again
          </Button>
        </div>
      {:else if editing}
        <form class="form-enter grid gap-6" novalidate oninput={clearError} onsubmit={submit}>
          <TextField id="goal-name" label="Event" placeholder="Birkebeinerrennet 2027" bind:value={name} />
          <TextField id="goal-date" label="Date" type="date" mono bind:value={eventDate} />
          <fieldset class="m-0 grid gap-2 border-0 p-0">
            <legend class="p-0 text-muted">Sport</legend>
            <div class="flex gap-2">
              {#each sports as item (item)}
                <Button variant={sport === item ? "accent" : "outline"} onclick={() => (sport = item)}>
                  {sportLabel(item)}
                </Button>
              {/each}
            </div>
          </fieldset>
          <TextField id="goal-distance" label="Distance (km)" inputmode="decimal" mono bind:value={distanceKm} />
          <TextField id="goal-target" label="Target time" placeholder="3:45:00" mono bind:value={target} />
          <NoteField
            id="goal-note"
            label="Where the target comes from"
            maxlength={1000}
            bind:value={note}
          />
          {#if error || saveError}
            <p class="font-medium" role="alert">{error || saveError}</p>
          {/if}
          <div class="flex flex-wrap gap-2">
            <Button type="submit" variant="accent" disabled={save.isPending}>Save</Button>
            <Button variant="quiet" onclick={() => (editing = false)}>Cancel</Button>
          </div>
          {#if goal}
            {#if confirming}
              <div class="grid gap-3 rounded-3xl border border-edge bg-field p-5" role="group">
                <p class="text-lg font-medium">Delete {goal.name}?</p>
                <div class="flex flex-wrap gap-2">
                  <Button variant="outline" disabled={remove.isPending} onclick={() => remove.mutate(goal.id)}>
                    Delete
                  </Button>
                  <Button variant="quiet" onclick={() => (confirming = false)}>Keep</Button>
                </div>
              </div>
            {:else}
              <div class="-ml-3">
                <Button variant="quiet" onclick={() => (confirming = true)}>Delete goal</Button>
              </div>
            {/if}
          {/if}
        </form>
      {:else if goal}
        {@const days = daysBetween(today, goal.eventDate)}
        <section class="grid gap-2">
          <p class="text-2xl font-medium tracking-tight">{goal.name}</p>
          <p class="text-muted">
            {sportLabel(goal.sport)} · {goal.distance / 1000} km · {formatDay(goal.eventDate)}
            {goal.eventDate.slice(0, 4)}
          </p>
          <p class="mt-4 text-[clamp(3rem,16vw,4.5rem)] leading-none font-light tracking-[-0.045em] tabular-nums">
            {days === 0 ? "Today" : days}
          </p>
          {#if days > 0}
            <p class="text-muted">{days === 1 ? "day to go" : "days to go"}</p>
          {/if}
          <p class="mt-4 font-mono text-xl tabular-nums">
            {formatTarget(goal.targetDuration)}
            <span class="text-muted">· {targetPace(goal)}</span>
          </p>
          {#if goal.note}
            <p class="text-muted">{goal.note}</p>
          {/if}
          <div class="mt-2 -ml-3">
            <Button variant="quiet" onclick={() => openForm(goal)}>Edit goal</Button>
          </div>
        </section>
        {#key goal.id}
          <PhaseList {goal} {today} />
        {/key}
      {:else if goals.data}
        <div class="empty grid justify-items-start gap-6 py-6">
          <p class="text-[1.75rem] leading-[1.15] font-light tracking-[-0.03em]">No goal ahead.</p>
          <Button variant="accent" onclick={() => openForm(null)}>Set a goal</Button>
        </div>
      {/if}
    </div>
  </div>
</div>

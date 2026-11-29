<script lang="ts">
  import { createMutation, createQuery, useQueryClient } from "@tanstack/svelte-query";
  import { isUnauthorized } from "../api/client";
  import {
    addEntry,
    changeEntry,
    deleteEntry,
    journalQueryKey,
    listJournal,
    profileQueryKey,
    readProfile,
    writeProfile,
    type EntryKind,
    type JournalEntry,
  } from "../api/journal";
  import { formatDay } from "../dates";
  import Button from "./Button.svelte";
  import NoteField from "./NoteField.svelte";
  import TextField from "./TextField.svelte";

  type Props = {
    today: string;
    onback: () => void;
  };

  let { today, onback }: Props = $props();

  const queryClient = useQueryClient();
  const kinds: { kind: EntryKind; label: string }[] = [
    { kind: "observation", label: "Observation" },
    { kind: "decision", label: "Decision" },
    { kind: "question", label: "Question" },
  ];

  const profile = createQuery(() => ({ queryKey: profileQueryKey, queryFn: readProfile }));
  const journal = createQuery(() => ({ queryKey: journalQueryKey, queryFn: listJournal }));

  const open = $derived((journal.data ?? []).filter((entry) => !entry.resolvedAt));
  const resolved = $derived((journal.data ?? []).filter((entry) => entry.resolvedAt));

  let profileDraft = $state<string | null>(null);
  let adding = $state(false);
  let kind = $state<EntryKind>("observation");
  let text = $state("");
  let reviewOn = $state("");
  let error = $state("");
  let showResolved = $state(false);

  const profileText = $derived(profileDraft ?? profile.data?.text ?? "");

  const saveProfile = createMutation(() => ({
    mutationFn: (value: string) => writeProfile(value),
    onSuccess: (saved) => {
      queryClient.setQueryData(profileQueryKey, saved);
      profileDraft = null;
    },
  }));

  const add = createMutation(() => ({
    mutationFn: addEntry,
    onSuccess: () => {
      adding = false;
      text = "";
      reviewOn = "";
      void queryClient.invalidateQueries({ queryKey: journalQueryKey });
    },
  }));

  const change = createMutation(() => ({
    mutationFn: (input: { entry: JournalEntry; resolved: boolean }) =>
      changeEntry(input.entry, input.resolved),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: journalQueryKey }),
  }));

  const remove = createMutation(() => ({
    mutationFn: (id: string) => deleteEntry(id),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: journalQueryKey }),
  }));

  const failure = $derived.by(() => {
    for (const mutation of [saveProfile, add, change, remove]) {
      if (mutation.isError && !isUnauthorized(mutation.error)) {
        return "Couldn't save. Try again.";
      }
    }
    return "";
  });

  function due(entry: JournalEntry): boolean {
    return !entry.resolvedAt && entry.reviewOn != null && entry.reviewOn <= today;
  }

  function submitEntry(event: SubmitEvent) {
    event.preventDefault();
    if (!text.trim()) {
      error = "Write the entry.";
      return;
    }
    if (reviewOn && reviewOn < today) {
      error = "Pick a review date from today on.";
      return;
    }
    error = "";
    add.mutate({ kind, text: text.trim(), ...(reviewOn ? { reviewOn } : {}) });
  }
</script>

{#snippet entryRow(entry: JournalEntry)}
  <li class="grid gap-1 border-b border-line py-4">
    <p class="flex flex-wrap gap-x-3 text-sm text-muted">
      <span class="font-medium tracking-[0.12em] uppercase">{entry.kind}</span>
      <span>{formatDay(entry.writtenOn)}</span>
      <span>{entry.author === "coach" ? "Coach" : "You"}</span>
      {#if entry.reviewOn}
        <span class={due(entry) ? "font-semibold text-accent" : ""}>
          {due(entry) ? "Due" : "Review"} {formatDay(entry.reviewOn)}
        </span>
      {/if}
    </p>
    <p class="whitespace-pre-line {entry.resolvedAt ? 'text-muted' : ''}">{entry.text}</p>
    <div class="-ml-3 flex flex-wrap">
      {#if entry.resolvedAt}
        <Button variant="quiet" disabled={change.isPending} onclick={() => change.mutate({ entry, resolved: false })}>
          Reopen
        </Button>
      {:else}
        <Button variant="quiet" disabled={change.isPending} onclick={() => change.mutate({ entry, resolved: true })}>
          Resolve
        </Button>
      {/if}
      <Button variant="quiet" disabled={remove.isPending} onclick={() => remove.mutate(entry.id)}>Delete</Button>
    </div>
  </li>
{/snippet}

<div class="pb-12">
  <div class="week-enter mx-auto max-w-272">
    <header class="-ml-3 pt-3">
      <Button variant="quiet" onclick={onback}>← Week</Button>
    </header>
    <h1 class="mt-4 text-[clamp(2.5rem,12vw,3rem)] leading-none font-light tracking-tighter">
      Coach
    </h1>
    <p class="mt-3 max-w-104 text-muted">
      What the coach remembers between reviews. You and the coach both write here.
    </p>

    <div class="mt-8 grid max-w-lg gap-10">
      {#if failure}
        <p class="font-medium" role="alert">{failure}</p>
      {/if}

      <section class="grid gap-3" aria-busy={profile.isPending}>
        <h2 class="text-base font-medium tracking-[0.16em] text-muted uppercase">Profile</h2>
        {#if profile.isError && profile.data === undefined}
          <p class="font-medium" role="alert">Couldn't load the profile.</p>
        {:else}
          <NoteField
            id="profile"
            label="Injuries, available days, technique, what has worked"
            maxlength={5000}
            rows={6}
            bind:value={() => profileText, (value) => (profileDraft = value)}
          />
          {#if profileDraft != null && profileDraft !== (profile.data?.text ?? "")}
            <div class="flex gap-2">
              <Button variant="accent" disabled={saveProfile.isPending} onclick={() => saveProfile.mutate(profileText)}>
                Save profile
              </Button>
              <Button variant="quiet" onclick={() => (profileDraft = null)}>Undo</Button>
            </div>
          {/if}
        {/if}
      </section>

      <section class="grid gap-3" aria-busy={journal.isPending}>
        <div class="flex items-center justify-between">
          <h2 class="text-base font-medium tracking-[0.16em] text-muted uppercase">Journal</h2>
          {#if !adding}
            <Button variant="outline" onclick={() => (adding = true)}>New entry</Button>
          {/if}
        </div>

        {#if adding}
          <form class="form-enter grid gap-4 rounded-3xl border border-edge bg-field p-5" novalidate onsubmit={submitEntry}>
            <div class="flex flex-wrap gap-2" role="group" aria-label="Kind">
              {#each kinds as item (item.kind)}
                <Button variant={kind === item.kind ? "accent" : "outline"} onclick={() => (kind = item.kind)}>
                  {item.label}
                </Button>
              {/each}
            </div>
            <NoteField id="entry-text" label="Entry" maxlength={2000} bind:value={text} />
            <TextField id="entry-review" label="Look again on (optional)" type="date" mono bind:value={reviewOn} />
            {#if error}
              <p class="font-medium" role="alert">{error}</p>
            {/if}
            <div class="flex gap-2">
              <Button type="submit" variant="accent" disabled={add.isPending}>Add</Button>
              <Button variant="quiet" onclick={() => (adding = false)}>Cancel</Button>
            </div>
          </form>
        {/if}

        {#if journal.isError && journal.data === undefined}
          <p class="font-medium" role="alert">Couldn't load the journal.</p>
        {:else if journal.data && open.length === 0}
          <p class="text-muted">Nothing open.</p>
        {:else}
          <ul class="m-0 list-none border-t border-line p-0">
            {#each open as entry (entry.id)}
              {@render entryRow(entry)}
            {/each}
          </ul>
        {/if}

        {#if resolved.length > 0}
          <div class="-ml-3">
            <Button variant="quiet" onclick={() => (showResolved = !showResolved)}>
              {showResolved ? "Hide resolved" : `Show resolved (${resolved.length})`}
            </Button>
          </div>
          {#if showResolved}
            <ul class="m-0 list-none border-t border-line p-0">
              {#each resolved as entry (entry.id)}
                {@render entryRow(entry)}
              {/each}
            </ul>
          {/if}
        {/if}
      </section>
    </div>
  </div>
</div>

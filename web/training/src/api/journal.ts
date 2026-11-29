import { request } from './client';

export type Profile = {
  text: string;
  updatedAt?: string | null;
};

export type EntryKind = 'observation' | 'decision' | 'question';

export type JournalEntry = {
  id: string;
  writtenOn: string;
  author: 'owner' | 'coach';
  kind: EntryKind;
  text: string;
  reviewOn?: string;
  resolvedAt?: string;
};

export const profileQueryKey = ['profile'] as const;
export const journalQueryKey = ['journal'] as const;

export function readProfile(): Promise<Profile> {
  return request('/training/profile');
}

export function writeProfile(text: string): Promise<Profile> {
  return request('/training/profile', { method: 'PUT', body: { text } });
}

/** Every open entry, oldest first, then the recently resolved ones. */
export function listJournal(): Promise<JournalEntry[]> {
  return request('/training/journal');
}

export function addEntry(input: {
  kind: EntryKind;
  text: string;
  reviewOn?: string;
}): Promise<JournalEntry> {
  return request('/training/journal', { method: 'POST', body: input });
}

export function changeEntry(
  entry: JournalEntry,
  resolved: boolean,
): Promise<JournalEntry> {
  const body: Record<string, unknown> = {
    kind: entry.kind,
    text: entry.text,
    resolved,
  };
  if (entry.reviewOn) {
    body.reviewOn = entry.reviewOn;
  }
  return request(`/training/journal/${entry.id}`, { method: 'PUT', body });
}

export async function deleteEntry(id: string): Promise<void> {
  await request(`/training/journal/${id}`, { method: 'DELETE' });
}

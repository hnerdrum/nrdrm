import type { SessionBody } from '../domain';

import { request } from './client';

/** How a session felt: effort 1–10 and a short note. */
export type Feel = {
  effort?: number;
  note?: string;
};

/** What the watch recorded for an imported session: beats per minute and
 * metres climbed. */
export type Measures = {
  averageHeartRate?: number;
  maxHeartRate?: number;
  elevationGain?: number;
};

export type LoggedSession = {
  id: string;
  onDate: string;
  body: SessionBody;
  measures?: Measures;
} & Feel;

export function describeMeasures(measures: Measures): string {
  const parts: string[] = [];
  if (measures.averageHeartRate != null) {
    parts.push(`HR ${measures.averageHeartRate} avg`);
  }
  if (measures.maxHeartRate != null) {
    parts.push(`${measures.maxHeartRate} max`);
  }
  if (measures.elevationGain != null) {
    parts.push(`${measures.elevationGain} m climbing`);
  }
  return parts.join(' · ');
}

export const sessionsQueryKey = ['sessions'] as const;

export function listSessions(
  from: string,
  to: string,
): Promise<LoggedSession[]> {
  const params = new URLSearchParams({ from, to });
  return request(`/training/sessions?${params}`);
}

export function latestSession(
  sport: SessionBody['sport'],
  through: string,
): Promise<LoggedSession | null> {
  const params = new URLSearchParams({ sport, through });
  return request(`/training/sessions/latest?${params}`);
}

export async function createSession(
  onDate: string,
  body: SessionBody,
  feel: Feel = {},
): Promise<void> {
  await request('/training/sessions', {
    method: 'POST',
    body: { onDate, body, ...feel },
  });
}

/** Replaces the date, body, effort and note: an omitted effort or note is
 * removed. */
export async function updateSession(
  id: string,
  onDate: string,
  body: SessionBody,
  feel: Feel = {},
): Promise<void> {
  await request(`/training/sessions/${id}`, {
    method: 'PUT',
    body: { onDate, body, ...feel },
  });
}

export async function deleteSession(id: string): Promise<void> {
  await request(`/training/sessions/${id}`, { method: 'DELETE' });
}

import { request } from './client';

/** An event the owner trains for. Distance is metres and the target is
 * seconds. */
export type Goal = {
  id: string;
  name: string;
  eventDate: string;
  sport: 'run' | 'ride' | 'ski';
  distance: number;
  targetDuration: number;
  note?: string;
};

export type GoalDraft = Omit<Goal, 'id'>;

export const goalsQueryKey = ['goals'] as const;

export function listGoals(): Promise<Goal[]> {
  return request('/training/goals');
}

export function createGoal(draft: GoalDraft): Promise<Goal> {
  return request('/training/goals', { method: 'POST', body: draft });
}

export function updateGoal(id: string, draft: GoalDraft): Promise<Goal> {
  return request(`/training/goals/${id}`, { method: 'PUT', body: draft });
}

export async function deleteGoal(id: string): Promise<void> {
  await request(`/training/goals/${id}`, { method: 'DELETE' });
}

/** The goal with the nearest event on or after today, as the server picks
 * it. */
export function currentGoal(goals: Goal[], today: string): Goal | null {
  return (
    goals
      .filter((goal) => goal.eventDate >= today)
      .sort((a, b) => a.eventDate.localeCompare(b.eventDate))[0] ?? null
  );
}

/** `h:mm:ss` from seconds. */
export function formatTarget(seconds: number): string {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  const rest = seconds % 60;
  return `${hours}:${String(minutes).padStart(2, '0')}:${String(rest).padStart(2, '0')}`;
}

/** Seconds from `h:mm:ss` or `h:mm`, or null. */
export function parseTarget(text: string): number | null {
  const match = /^(\d+):([0-5]\d)(?::([0-5]\d))?$/.exec(text.trim());
  if (!match) {
    return null;
  }
  const seconds =
    Number(match[1]) * 3600 + Number(match[2]) * 60 + Number(match[3] ?? 0);
  return seconds > 0 ? seconds : null;
}

/** Pace per km for a run or ski, speed for a ride. */
export function targetPace(goal: GoalDraft): string {
  if (goal.sport === 'ride') {
    return `${((goal.distance * 3.6) / goal.targetDuration).toFixed(1)} km/h`;
  }
  const perKm = Math.round((goal.targetDuration * 1000) / goal.distance);
  return `${Math.floor(perKm / 60)}:${String(perKm % 60).padStart(2, '0')} /km`;
}

export function daysBetween(from: string, to: string): number {
  return Math.round(
    (Date.parse(`${to}T00:00:00Z`) - Date.parse(`${from}T00:00:00Z`)) /
      86_400_000,
  );
}

/** A dated part of the training towards a goal. */
export type Phase = {
  id: string;
  goalId: string;
  name: string;
  startsOn: string;
  endsOn: string;
  weeklyMinutes: number;
  /** Percent of sessions that should be hard (effort 7–10). */
  hardShare: number;
  focus?: string;
};

export type PhaseDraft = Omit<Phase, 'id' | 'goalId'>;

export const phasesQueryKey = (goalId: string) =>
  [...goalsQueryKey, goalId, 'phases'] as const;

export function listPhases(goalId: string): Promise<Phase[]> {
  return request(`/training/goals/${goalId}/phases`);
}

export function createPhase(goalId: string, draft: PhaseDraft): Promise<Phase> {
  return request(`/training/goals/${goalId}/phases`, {
    method: 'POST',
    body: draft,
  });
}

export function updatePhase(id: string, draft: PhaseDraft): Promise<Phase> {
  return request(`/training/phases/${id}`, { method: 'PUT', body: draft });
}

export async function deletePhase(id: string): Promise<void> {
  await request(`/training/phases/${id}`, { method: 'DELETE' });
}

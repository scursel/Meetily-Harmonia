'use client';

import { useMemo } from 'react';
import { useConfig } from '@/contexts/ConfigContext';

/**
 * Pure display-name resolver shared by the UI badge hook and markdown export.
 * Custom name from mapping, else Falante N from speaker_(\d+), else the raw id.
 */
export function resolveSpeakerDisplayName(
  speakerId: string,
  mapping: Record<string, string>
): string {
  const customName = mapping[speakerId];
  if (customName) {
    return customName;
  }
  const num = speakerId.match(/speaker_(\d+)/i)?.[1];
  if (num) {
    return `Falante ${num}`;
  }
  return speakerId;
}

/**
 * Speaker names are scoped PER MEETING: diarization labels (speaker_1, ...)
 * are only meaningful within their own recording, so names from one meeting
 * must never carry over to another.
 */
export const SPEAKER_NAMES_STORAGE_KEY = 'speakerNamesByMeeting';

export type SpeakerNamesByMeeting = Record<string, Record<string, string>>;

export function readAllSpeakerNames(): SpeakerNamesByMeeting {
  try {
    const raw = localStorage.getItem(SPEAKER_NAMES_STORAGE_KEY);
    if (raw) {
      return JSON.parse(raw) as SpeakerNamesByMeeting;
    }
  } catch (error) {
    console.error('Failed to read speakerNamesByMeeting from localStorage:', error);
  }
  return {};
}

export function readSpeakerNamesForMeeting(
  meetingId?: string | null
): Record<string, string> {
  if (!meetingId) return {};
  return readAllSpeakerNames()[meetingId] ?? {};
}

export function writeSpeakerNamesForMeeting(
  meetingId: string | null | undefined,
  mapping: Record<string, string>
): void {
  if (!meetingId) return;
  try {
    const all = readAllSpeakerNames();
    all[meetingId] = mapping;
    localStorage.setItem(SPEAKER_NAMES_STORAGE_KEY, JSON.stringify(all));
  } catch (error) {
    console.error('Failed to persist speakerNamesByMeeting:', error);
  }
}

/**
 * Hook to get speaker name display logic with custom names support
 */
export function useSpeakerNames(meetingId?: string | null) {
  const { speakerNamesByMeeting } = useConfig();
  const speakerNamesMapping: Record<string, string> = meetingId
    ? (speakerNamesByMeeting[meetingId] ?? {})
    : {};

  /**
   * Get display name for a speaker (uses custom name if available)
   */
  const getSpeakerDisplayName = (speakerId?: string): string | undefined => {
    if (!speakerId) return undefined;
    return resolveSpeakerDisplayName(speakerId, speakerNamesMapping);
  };

  /**
   * Get badge info including color and label for a speaker
   */
  const getSpeakerBadge = (speakerId?: string) => {
    if (!speakerId) return null;
    
    const getSpeakerNumber = (sid: string): number => {
      const match = sid.match(/speaker_(\d+)/i);
      return match ? parseInt(match[1], 10) : 0;
    };

    const palettes = [
      'bg-blue-100 text-blue-800 border-blue-200',
      'bg-emerald-100 text-emerald-800 border-emerald-200',
      'bg-purple-100 text-purple-800 border-purple-200',
      'bg-amber-100 text-amber-800 border-amber-200',
      'bg-rose-100 text-rose-800 border-rose-200',
      'bg-cyan-100 text-cyan-800 border-cyan-200',
    ];

    const num = getSpeakerNumber(speakerId);
    const colorClass = isNaN(num) 
      ? 'bg-gray-100 text-gray-800 border-gray-200' 
      : palettes[(num - 1) % palettes.length];
    
    const label = getSpeakerDisplayName(speakerId);

    return { colorClass, label };
  };

  return {
    speakerNamesMapping,
    getSpeakerDisplayName,
    getSpeakerBadge,
  };
}

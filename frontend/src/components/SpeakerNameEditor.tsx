'use client';

import { useState, useEffect, useRef, useCallback } from 'react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from '@/components/ui/dialog';
import { Volume2, Square, RotateCcw, Users } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { SpeakerNamesMapping } from '@/types';
import { useConfig } from '@/contexts/ConfigContext';

export interface SpeakerSampleSegment {
  speaker?: string | null;
  audio_start_time?: number | null;
  audio_end_time?: number | null;
  duration?: number | null;
  text?: string | null;
  words?: Array<{ word?: string; start?: number; end?: number }> | null;
}

function segmentWordCount(seg: SpeakerSampleSegment): number {
  if (seg.words && seg.words.length > 0) return seg.words.length;
  const text = (seg.text ?? '').trim();
  return text ? text.split(/\s+/).length : 0;
}

/**
 * Picks where to sample this speaker's voice from: the segment where they
 * demonstrably spoke the most (word count first, duration as tiebreak),
 * starting at their first word — not merely the longest segment, which can
 * be mostly silence or a mumbled interjection attributed to them.
 */
export function pickSampleWindow(
  segments: SpeakerSampleSegment[],
  speakerId: string
): { startSecs: number; fetchSecs: number } | null {
  const candidates = segments
    .filter((seg) => seg.speaker === speakerId && seg.audio_start_time != null)
    .map((seg) => {
      const segStart = seg.audio_start_time as number;
      const segEnd =
        seg.audio_end_time ?? (seg.duration != null ? segStart + seg.duration : undefined);
      const firstWord = seg.words?.find((w) => typeof w.start === 'number')?.start;
      const clipStart = firstWord ?? segStart;
      const span = Math.max(0, (segEnd ?? clipStart + 15) - clipStart);
      return { clipStart, span, wordCount: segmentWordCount(seg) };
    })
    .filter((c) => c.span > 0 || c.wordCount > 0);

  if (candidates.length === 0) return null;
  candidates.sort((a, b) => b.wordCount - a.wordCount || b.span - a.span);
  const chosen =
    candidates.find((c) => c.wordCount >= 5 && c.span >= 1.5) ?? candidates[0];
  return {
    startSecs: chosen.clipStart,
    fetchSecs: Math.min(Math.max(chosen.span, 1.5), 15),
  };
}

/** Loudest continuous window (default 3s) inside a decoded clip, by RMS energy. */
export function findLoudestWindow(
  buffer: AudioBuffer,
  windowSecs = 3
): { offset: number; length: number } {
  const data = buffer.getChannelData(0);
  const sr = buffer.sampleRate;
  const winSamples = Math.floor(sr * windowSecs);
  if (data.length <= winSamples) return { offset: 0, length: buffer.duration };

  const hop = Math.max(1, Math.floor(sr * 0.25));
  const blockCount = Math.floor(data.length / hop);
  const energies = new Float64Array(blockCount);
  for (let b = 0; b < blockCount; b++) {
    let sum = 0;
    const from = b * hop;
    const to = Math.min(from + hop, data.length);
    for (let i = from; i < to; i++) sum += data[i] * data[i];
    energies[b] = sum;
  }
  const winBlocks = Math.max(1, Math.round(winSamples / hop));
  let bestIdx = 0;
  let bestEnergy = -1;
  let running = 0;
  for (let b = 0; b < blockCount; b++) {
    running += energies[b];
    if (b >= winBlocks) running -= energies[b - winBlocks];
    if (b >= winBlocks - 1 && running > bestEnergy) {
      bestEnergy = running;
      bestIdx = b - winBlocks + 1;
    }
  }
  const offset = (bestIdx * hop) / sr;
  return { offset, length: Math.min(windowSecs, buffer.duration - offset) };
}

interface SpeakerNameEditorProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  detectedSpeakers: string[]; // List of unique speakers from transcripts
  meetingId?: string | null; // names are scoped to this meeting
  meetingFolderPath?: string | null; // enables voice samples
  segments?: SpeakerSampleSegment[]; // timed segments for voice samples
}

export function SpeakerNameEditor({
  open,
  onOpenChange,
  detectedSpeakers,
  meetingId,
  meetingFolderPath,
  segments = [],
}: SpeakerNameEditorProps) {
  const { speakerNamesByMeeting, updateSpeakerNamesForMeeting } = useConfig();
  const savedForMeeting: SpeakerNamesMapping = meetingId
    ? (speakerNamesByMeeting[meetingId] ?? {})
    : {};
  const [localMapping, setLocalMapping] = useState<SpeakerNamesMapping>(savedForMeeting);

  useEffect(() => {
    // Sync local state when the dialog opens for a meeting
    if (open) {
      setLocalMapping(meetingId ? (speakerNamesByMeeting[meetingId] ?? {}) : {});
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, meetingId]);

  const handleNameChange = (speakerId: string, newName: string) => {
    // Store exactly what was typed (even empty) so the field can be cleared;
    // trimming/fallback happen on save/display, not per keystroke.
    setLocalMapping(prev => ({
      ...prev,
      [speakerId]: newName,
    }));
  };

  const getSpeakerNumber = (speakerId: string): number => {
    const match = speakerId.match(/speaker_(\d+)/i);
    return match ? parseInt(match[1], 10) : 0;
  };

  const getDefaultName = (speakerId: string): string => {
    // Returns default display name based on speaker number
    const num = getSpeakerNumber(speakerId);
    return num > 0 ? `Falante ${num}` : speakerId;
  };

  const handleSave = () => {
    // Names belong to this meeting only (labels repeat every recording).
    // Persist trimmed names; empty entries are dropped so display falls
    // back to "Falante N" everywhere else.
    const cleaned: SpeakerNamesMapping = {};
    for (const [speakerId, name] of Object.entries(localMapping)) {
      const trimmed = name.trim();
      if (trimmed) cleaned[speakerId] = trimmed;
    }
    updateSpeakerNamesForMeeting(meetingId, cleaned);
    onOpenChange(false);
  };

  // --- Voice sample playback (hear who a label actually is) ---
  const audioCtxRef = useRef<AudioContext | null>(null);
  const sourceRef = useRef<AudioBufferSourceNode | null>(null);
  const [playingSpeaker, setPlayingSpeaker] = useState<string | null>(null);
  const [sampleError, setSampleError] = useState<string | null>(null);

  const stopSample = useCallback(() => {
    if (sourceRef.current) {
      try { sourceRef.current.stop(); } catch { /* already stopped */ }
      sourceRef.current = null;
    }
    setPlayingSpeaker(null);
  }, []);

  useEffect(() => {
    if (!open) stopSample();
  }, [open, stopSample]);

  useEffect(() => () => {
    stopSample();
    audioCtxRef.current?.close().catch(() => {});
  }, [stopSample]);

  const playSample = async (speakerId: string) => {
    if (playingSpeaker === speakerId) {
      stopSample();
      return;
    }
    const pick = pickSampleWindow(segments, speakerId);
    if (!pick || !meetingFolderPath) return;
    stopSample();
    setSampleError(null);
    setPlayingSpeaker(speakerId);
    try {
      const bytes = await invoke<number[]>('read_audio_clip', {
        filePath: meetingFolderPath,
        startSecs: pick.startSecs,
        durationSecs: pick.fetchSecs,
      });
      const Ctx = window.AudioContext || (window as any).webkitAudioContext;
      if (!audioCtxRef.current) audioCtxRef.current = new Ctx();
      const ctx = audioCtxRef.current;
      if (ctx.state === 'suspended') await ctx.resume();
      const buffer = await ctx.decodeAudioData(new Uint8Array(bytes).buffer);
      const { offset, length } = findLoudestWindow(buffer);
      const source = ctx.createBufferSource();
      source.buffer = buffer;
      source.connect(ctx.destination);
      source.onended = () => {
        if (sourceRef.current === source) {
          sourceRef.current = null;
          setPlayingSpeaker(null);
        }
      };
      sourceRef.current = source;
      source.start(0, offset);
      source.stop(ctx.currentTime + length + 0.05);
    } catch (error) {
      console.error('Failed to play speaker sample:', error);
      setSampleError(speakerId);
      setPlayingSpeaker(null);
    }
  };

  const handleReset = () => {
    setLocalMapping({});
  };

  const getColorForSpeaker = (speakerId: string): string => {
    const palettes = [
      'bg-blue-100 text-blue-800 border-blue-200',
      'bg-emerald-100 text-emerald-800 border-emerald-200',
      'bg-purple-100 text-purple-800 border-purple-200',
      'bg-amber-100 text-amber-800 border-amber-200',
      'bg-rose-100 text-rose-800 border-rose-200',
      'bg-cyan-100 text-cyan-800 border-cyan-200',
    ];
    const n = getSpeakerNumber(speakerId);
    return n <= 0
      ? 'bg-slate-100 text-slate-700 border-slate-200'
      : palettes[(n - 1) % palettes.length];
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        hideCloseButton={false}
        className="max-w-2xl w-[calc(100%-2rem)] max-h-[82vh] overflow-hidden flex flex-col p-0 gap-0 rounded-xl"
      >
        <DialogHeader className="shrink-0 px-6 pt-5 pb-4 border-b border-slate-100 pr-16">
          <div className="flex items-center gap-3">
            <div className="flex h-9 w-9 items-center justify-center rounded-lg bg-slate-100 text-slate-600">
              <Users className="h-4 w-4" />
            </div>
            <div>
              <DialogTitle className="text-xl leading-tight">Editar nomes dos falantes</DialogTitle>
              <DialogDescription className="mt-1 text-sm text-slate-500">
                Personalize como cada voz aparece nas transcrições.
              </DialogDescription>
            </div>
          </div>
        </DialogHeader>

        {/* Content */}
        <div className="flex-1 overflow-y-auto px-6 py-5 custom-scrollbar">
          <p className="text-sm text-slate-600 mb-5">
            Personalize os nomes dos falantes detectados na transcrição. O sistema identificou{' '}
            <span className="font-semibold text-slate-900">{detectedSpeakers.length}</span> falante(s).
          </p>

          {detectedSpeakers.map((speakerId) => {
            const currentName = localMapping[speakerId] ?? getDefaultName(speakerId);
            const colorClass = getColorForSpeaker(speakerId);
            const samplePick = pickSampleWindow(segments, speakerId);

            return (
              <div key={speakerId} className="mb-3 rounded-xl border border-slate-200 bg-slate-50/50 p-3">
                <Label htmlFor={`speaker-name-${speakerId}`} className={`inline-flex items-center text-xs font-semibold px-2 py-1 rounded-full border mb-2 ${colorClass}`}>
                  {getSpeakerNumber(speakerId) > 0 ? `Falante ${getSpeakerNumber(speakerId)}` : speakerId}
                </Label>
                <div className="flex items-center gap-2">
                  <Input
                    id={`speaker-name-${speakerId}`}
                    value={currentName}
                    onChange={(e) => handleNameChange(speakerId, e.target.value)}
                    placeholder="Digite o nome..."
                    className="flex-1 h-10 bg-white"
                  />
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="h-10 w-10 p-0 shrink-0 bg-white"
                    onClick={() => playSample(speakerId)}
                    disabled={!meetingFolderPath || !samplePick}
                    title={
                      !meetingFolderPath
                        ? 'Áudio da reunião indisponível para amostra'
                        : !samplePick
                          ? 'Sem trecho com tempo para este falante'
                          : playingSpeaker === speakerId
                            ? 'Parar amostra'
                            : 'Ouvir amostra da voz deste falante'
                    }
                  >
                    {playingSpeaker === speakerId ? <Square className="h-4 w-4" /> : <Volume2 className="h-4 w-4" />}
                  </Button>
                </div>
                {sampleError === speakerId && (
                  <p className="text-xs text-red-500 mt-1">Não foi possível carregar a amostra de voz.</p>
                )}
              </div>
            );
          })}

          {detectedSpeakers.length === 0 && (
            <div className="text-center py-8 text-slate-500">
              <p>Nenhum falante detectado ainda.</p>
              <p className="text-sm mt-2">Os nomes aparecerão automaticamente quando a diarização identificar os falantes.</p>
            </div>
          )}
        </div>

        {/* Footer */}
        <DialogFooter className="shrink-0 border-t border-slate-100 bg-slate-50/70 px-6 py-4 flex gap-3">
          <Button
            variant="outline"
            onClick={handleReset}
            className="bg-white"
            disabled={Object.keys(localMapping).length === 0}
          >
            <RotateCcw className="h-4 w-4 mr-2" />
            Restaurar Padrões
          </Button>
          <Button onClick={handleSave} disabled={detectedSpeakers.length === 0}>
            Salvar Alterações
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

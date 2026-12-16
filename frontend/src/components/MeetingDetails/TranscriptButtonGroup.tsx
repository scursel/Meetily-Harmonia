"use client";

import { useState, useCallback } from 'react';
import { Button } from '@/components/ui/button';
import { ButtonGroup } from '@/components/ui/button-group';
import { Copy, FolderOpen, RefreshCw, PenSquare, Download } from 'lucide-react';
import Analytics from '@/lib/analytics';
import { RetranscribeDialog } from './RetranscribeDialog';
import { useConfig } from '@/contexts/ConfigContext';
import { SpeakerNameEditor } from '@/components/SpeakerNameEditor';
import { TranscriptExport } from '@/components/TranscriptExport';
import { useMemo } from 'react';

interface TranscriptButtonGroupProps {
  transcriptCount: number;
  onCopyTranscript: () => void;
  onOpenMeetingFolder: () => Promise<void>;
  meetingId?: string;
  meetingFolderPath?: string | null;
  onRefetchTranscripts?: () => Promise<void>;
  transcripts?: any[];
  meetingTitle?: string;
  summary?: any;
}


export function TranscriptButtonGroup({
  transcriptCount,
  onCopyTranscript,
  onOpenMeetingFolder,
  meetingId,
  meetingFolderPath,
  onRefetchTranscripts,
  transcripts = [],
  meetingTitle = '',
  summary,
}: TranscriptButtonGroupProps) {
  const { betaFeatures, speakerNamesByMeeting, featureFlags } = useConfig();
  const [showRetranscribeDialog, setShowRetranscribeDialog] = useState(false);
  const [showSpeakerEditor, setShowSpeakerEditor] = useState(false);
  const [showExportModal, setShowExportModal] = useState(false);

  const handleRetranscribeComplete = useCallback(async () => {
    // Refetch transcripts to show the updated data
    if (onRefetchTranscripts) {
      await onRefetchTranscripts();
    }
  }, [onRefetchTranscripts]);

  // Extract unique speakers from transcripts
  const detectedSpeakers = useMemo(() => {
    const speakerSet = new Set<string>();
    transcripts.forEach((t: any) => {
      if (t.speaker) {
        speakerSet.add(t.speaker);
      }
    });
    return Array.from(speakerSet).sort((a: string, b: string) => {
      const numA = parseInt(a.match(/\d+/)?.[0] || '0');
      const numB = parseInt(b.match(/\d+/)?.[0] || '0');
      return numA - numB;
    });
  }, [transcripts]);

  // Map speaker display name
  const getSpeakerDisplayName = (speakerId?: string): string | undefined => {
    if (!speakerId) return undefined;
    
    // Check for custom name first (scoped to this meeting)
    const customName = meetingId ? speakerNamesByMeeting[meetingId]?.[speakerId] : undefined;
    if (customName) {
      return customName;
    }
    
    // Default to "Falante X" format
    const num = speakerId.match(/speaker_(\d+)/i)?.[1];
    if (num) {
      return `Falante ${num}`;
    }
    
    return speakerId;
  };

  return (
    <div className="flex items-center justify-center w-full gap-2 flex-wrap">
      <ButtonGroup>
        <Button
          variant="outline"
          size="sm"
          className="px-2 @[22rem]:px-3"
          onClick={() => {
            Analytics.trackButtonClick('copy_transcript', 'meeting_details');
            onCopyTranscript();
          }}
          disabled={transcriptCount === 0}
          title={transcriptCount === 0 ? 'No transcript available' : 'Copy Transcript'}
        >
          <Copy />
          <span className="hidden @[22rem]:inline">Copiar</span>
        </Button>

        <Button
          size="sm"
          variant="outline"
          className="px-2 @[22rem]:px-4"
          onClick={() => {
            Analytics.trackButtonClick('open_recording_folder', 'meeting_details');
            onOpenMeetingFolder();
          }}
          title="Abrir Pasta da Gravação"
        >
          <FolderOpen className="@[22rem]:mr-2" size={18} />
          <span className="hidden @[22rem]:inline">Gravação</span>
        </Button>

        {betaFeatures.importAndRetranscribe && meetingId && meetingFolderPath && (
          <Button
            size="sm"
            variant="outline"
            className="bg-gradient-to-r from-blue-50 to-purple-50 hover:from-blue-100 hover:to-purple-100 border-blue-200 px-2 @[22rem]:px-4"
            onClick={() => {
              Analytics.trackButtonClick('enhance_transcript', 'meeting_details');
              setShowRetranscribeDialog(true);
            }}
            title="Retranscreva para aprimorar seu áudio gravado"
          >
            <RefreshCw className="@[22rem]:mr-2" size={18} />
            <span className="hidden @[22rem]:inline">Aprimorar</span>
          </Button>
        )}

        {/* Edit Speakers button - only show if there are transcripts with speakers */}
        {featureFlags.speakerNames && detectedSpeakers.length > 0 && (
          <Button
            size="sm"
            variant="outline"
            className="px-2 @[22rem]:px-4"
            onClick={() => {
              Analytics.trackButtonClick('edit_speakers', 'meeting_details');
              setShowSpeakerEditor(true);
            }}
            title="Editar nomes dos falantes"
          >
            <PenSquare className="@[22rem]:mr-2" size={18} />
            <span className="hidden @[22rem]:inline">Editar Falantes</span>
          </Button>
        )}

        {/* Export MD button */}
        {featureFlags.markdownExport && (
          <Button
            size="sm"
            variant="outline"
            className="px-2 @[22rem]:px-4"
            onClick={() => {
              Analytics.trackButtonClick('export_md', 'meeting_details');
              setShowExportModal(true);
            }}
            title="Exportar para Markdown"
            disabled={transcriptCount === 0}
          >
            <Download className="@[22rem]:mr-2" size={18} />
            <span className="hidden @[22rem]:inline">Exportar MD</span>
          </Button>
        )}
      </ButtonGroup>

      {betaFeatures.importAndRetranscribe && meetingId && meetingFolderPath && (
        <RetranscribeDialog
          open={showRetranscribeDialog}
          onOpenChange={setShowRetranscribeDialog}
          meetingId={meetingId}
          meetingFolderPath={meetingFolderPath}
          onComplete={handleRetranscribeComplete}
        />
      )}

      {/* Speaker Name Editor Modal */}
      <SpeakerNameEditor
        open={showSpeakerEditor}
        onOpenChange={setShowSpeakerEditor}
        detectedSpeakers={detectedSpeakers}
        meetingId={meetingId}
        meetingFolderPath={meetingFolderPath}
        segments={transcripts}
      />

      {/* Transcript Export Modal */}
      <TranscriptExport
        open={showExportModal}
        onOpenChange={setShowExportModal}
        transcripts={transcripts}
        meetingTitle={meetingTitle}
        summary={summary}
        meetingId={meetingId}
      />
    </div>
  );
}

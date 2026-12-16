import { VirtualizedTranscriptView } from '@/components/VirtualizedTranscriptView';
import { PermissionWarning } from '@/components/PermissionWarning';
import { Button } from '@/components/ui/button';
import { ButtonGroup } from '@/components/ui/button-group';
import { Copy, GlobeIcon, Users, FileText } from 'lucide-react';
import { useTranscripts } from '@/contexts/TranscriptContext';
import { useConfig } from '@/contexts/ConfigContext';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { usePermissionCheck } from '@/hooks/usePermissionCheck';
import { ModalType } from '@/hooks/useModalState';
import { useIsLinux } from '@/hooks/usePlatform';
import { useMemo, useState } from 'react';
import { SpeakerNameEditor } from '@/components/SpeakerNameEditor';
import { TranscriptExport } from '@/components/TranscriptExport';
import { useSpeakerNames } from '@/hooks/useSpeakerNames';

/**
 * TranscriptPanel Component
 *
 * Displays transcript content with controls for copying and language settings.
 * Uses TranscriptContext, ConfigContext, and RecordingStateContext internally.
 */

interface TranscriptPanelProps {
  // indicates stop-processing state for transcripts; derived from backend statuses.
  isProcessingStop: boolean;
  isStopping: boolean;
  showModal: (name: ModalType, message?: string) => void;
}

export function TranscriptPanel({
  isProcessingStop,
  isStopping,
  showModal
}: TranscriptPanelProps) {
  // Contexts
  const { transcripts, transcriptContainerRef, copyTranscript, meetingTitle, exportToMarkdown, currentMeetingId } = useTranscripts();
  const { transcriptModelConfig, featureFlags } = useConfig();
  const { isRecording, isPaused } = useRecordingState();
  const { checkPermissions, isChecking, hasSystemAudio, hasMicrophone } = usePermissionCheck();
  const isLinux = useIsLinux();
  
  // Get speaker names from custom hook (scoped to the live meeting)
  const { getSpeakerBadge } = useSpeakerNames(currentMeetingId);

  // Local state for modals
  const [isSpeakerEditorOpen, setIsSpeakerEditorOpen] = useState(false);
  const [isExportModalOpen, setIsExportModalOpen] = useState(false);
  
  // Extract unique speakers from transcripts
  const detectedSpeakers = useMemo(() => {
    const speakerSet = new Set<string>();
    transcripts.forEach(t => {
      if (t.speaker) {
        speakerSet.add(t.speaker);
      }
    });
    return Array.from(speakerSet).sort((a, b) => {
      const numA = parseInt(a.match(/\d+/)?.[0] || '0');
      const numB = parseInt(b.match(/\d+/)?.[0] || '0');
      return numA - numB;
    });
  }, [transcripts]);

  // Update speaker name mapping when button clicked
  const handleEditSpeakers = () => {
    setIsSpeakerEditorOpen(true);
  };

  // Export markdown with summary option
  const handleExportWithSummary = async (options: { includeSummary: boolean }) => {
    await exportToMarkdown(options.includeSummary);
  };

  // Convert transcripts to segments for virtualized view
  const segments = useMemo(() =>
    transcripts.map(t => ({
      id: t.id,
      timestamp: t.audio_start_time ?? 0,
      endTime: t.audio_end_time,
      text: t.text,
      confidence: t.confidence,
      speaker: t.speaker,
    })),
    [transcripts]
  );

  return (
    <div ref={transcriptContainerRef} className="w-full border-r border-gray-200 bg-white flex flex-col overflow-y-auto">
      {/* Title area - Sticky header */}
      <div className="sticky top-0 z-10 bg-white p-4 border-gray-200">
        <div className="flex flex-col space-y-3">
          <div className="flex  flex-col space-y-2">
            <div className="flex justify-center  items-center space-x-2">
              <ButtonGroup>
                {transcripts?.length > 0 && (
                  <>
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={copyTranscript}
                      title="Copy Transcript"
                    >
                      <Copy />
                      <span className='hidden md:inline'>
                        Copy
                      </span>
                    </Button>
                    
                    {featureFlags.markdownExport && (
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={() => setIsExportModalOpen(true)}
                        title="Export as Markdown"
                        disabled={transcripts.length === 0}
                      >
                        <FileText />
                        <span className='hidden md:inline'>
                          Export MD
                        </span>
                      </Button>
                    )}

                    {featureFlags.speakerNames && detectedSpeakers.length > 0 && (
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={handleEditSpeakers}
                        title="Edit Speaker Names"
                      >
                        <Users />
                        <span className='hidden md:inline'>
                          Edit Speakers
                        </span>
                      </Button>
                    )}
                    
                    {transcriptModelConfig.provider === "localWhisper" &&
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={() => showModal('languageSettings')}
                        title="Language"
                      >
                        <GlobeIcon />
                        <span className='hidden md:inline'>
                          Language
                        </span>
                      </Button>
                    }
                  </>
                )}
              </ButtonGroup>
            </div>
          </div>
        </div>
      </div>

      {/* Permission Warning - Not needed on Linux */}
      {!isRecording && !isChecking && !isLinux && (
        <div className="flex justify-center px-4 pt-4">
          <PermissionWarning
            hasMicrophone={hasMicrophone}
            hasSystemAudio={hasSystemAudio}
            onRecheck={checkPermissions}
            isRechecking={isChecking}
          />
        </div>
      )}

      {/* Speaker Name Editor Modal */}
      <SpeakerNameEditor
        open={isSpeakerEditorOpen}
        onOpenChange={setIsSpeakerEditorOpen}
        detectedSpeakers={detectedSpeakers}
        meetingId={currentMeetingId}
        segments={transcripts}
      />

      {/* Transcript Export Modal */}
      <TranscriptExport
        open={isExportModalOpen}
        onOpenChange={setIsExportModalOpen}
        transcripts={transcripts}
        meetingTitle={meetingTitle}
        meetingId={currentMeetingId}
      />

      {/* Transcript content */}
      <div className="pb-20">
        <div className="flex justify-center">
          <div className="w-2/3 max-w-[750px]">
            <VirtualizedTranscriptView
              segments={segments}
              isRecording={isRecording}
              isPaused={isPaused}
              isProcessing={isProcessingStop}
              isStopping={isStopping}
              enableStreaming={isRecording}
              showConfidence={true}
              getSpeakerBadge={getSpeakerBadge}
            />
          </div>
        </div>
      </div>
    </div>
  );
}

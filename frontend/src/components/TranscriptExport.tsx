'use client';

import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from '@/components/ui/dialog';
import { Label } from '@/components/ui/label';
import { Download } from 'lucide-react';
import { Transcript } from '@/types';
import { toast } from 'sonner';
import { useSpeakerNames } from '@/hooks/useSpeakerNames';

interface TranscriptExportProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  transcripts: Transcript[];
  meetingTitle?: string;
  summary?: any; // Could be SummaryDataResponse or Summary
  meetingId?: string | null; // speaker names are scoped per meeting
}

export function TranscriptExport({
  open,
  onOpenChange,
  transcripts,
  meetingTitle,
  summary,
  meetingId,
}: TranscriptExportProps) {
  const [includeSummary, setIncludeSummary] = useState(true);
  const [isExporting, setIsExporting] = useState(false);
  const { getSpeakerDisplayName } = useSpeakerNames(meetingId);

  // The `transcripts` prop only holds the pages loaded so far (100 at a time,
  // more as the user scrolls). Exporting from it would truncate the file, so
  // fetch the full transcript for this meeting when the dialog opens.
  const [allTranscripts, setAllTranscripts] = useState<Transcript[] | null>(null);
  const [isLoadingAll, setIsLoadingAll] = useState(false);

  const fetchAllForExport = async (): Promise<Transcript[]> => {
    if (!meetingId) return transcripts;
    try {
      const first = await invoke<{ transcripts: Transcript[]; total_count: number }>(
        'api_get_meeting_transcripts',
        { meetingId, limit: 1, offset: 0 }
      );
      if (!first.total_count) return transcripts;
      const all = await invoke<{ transcripts: Transcript[] }>(
        'api_get_meeting_transcripts',
        { meetingId, limit: first.total_count, offset: 0 }
      );
      return all.transcripts?.length ? all.transcripts : transcripts;
    } catch (error) {
      console.error('Failed to fetch full transcript for export, using loaded segments:', error);
      return transcripts;
    }
  };

  useEffect(() => {
    if (!open || !meetingId) {
      setAllTranscripts(null);
      setIsLoadingAll(false);
      return;
    }
    let cancelled = false;
    setIsLoadingAll(true);
    fetchAllForExport()
      .then((full) => {
        if (!cancelled) setAllTranscripts(full);
      })
      .finally(() => {
        if (!cancelled) setIsLoadingAll(false);
      });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, meetingId]);

  // Format seconds from the start of the recording as [MM:SS]
  const formatRecordingTime = (seconds: number | undefined): string => {
    if (seconds === undefined) return '[--:--]';
    const totalSeconds = Math.floor(seconds);
    const minutes = Math.floor(totalSeconds / 60);
    const secs = totalSeconds % 60;
    return `[${minutes.toString().padStart(2, '0')}:${secs.toString().padStart(2, '0')}]`;
  };

  const generateMarkdown = (sourceTranscripts: Transcript[] = allTranscripts ?? transcripts): string => {
    const date = new Date().toLocaleDateString('pt-BR', {
      year: 'numeric',
      month: 'long',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
    });

    let md = `# ${meetingTitle || 'Transcrição de Reunião'}\n\n`;
    md += `**Data:** ${date}\n\n`;
    md += `---\n\n`;

    // Group by speaker
    const groupedBySpeaker: Record<string, Transcript[]> = {};
    
    sourceTranscripts.forEach(segment => {
      const speakerId = segment.speaker || 'unknown';
      if (!groupedBySpeaker[speakerId]) {
        groupedBySpeaker[speakerId] = [];
      }
      groupedBySpeaker[speakerId].push(segment);
    });

    // Generate transcript content
    for (const [speakerId, segments] of Object.entries(groupedBySpeaker)) {
      // Get display name (custom name from editor, or fallback "Falante X")
      const speakerDisplayName = getSpeakerDisplayName(speakerId) ?? speakerId;

      md += `## ${speakerDisplayName}\n\n`;
      
      segments.forEach(segment => {
        const time = formatRecordingTime(segment.audio_start_time);

        md += `- **${time}:** ${segment.text}\n\n`;
      });
    }

    // Add summary if requested
    if (includeSummary && summary) {
      md += `\n---\n\n`;
      md += `## Resumo da Reunião\n\n`;

      if (typeof summary === 'string') {
        md += `${summary}\n\n`;
      } else if (Array.isArray(summary)) {
        // BlockNote format
        summary.forEach(block => {
          if (block.type === 'heading') {
            const title = block.props?.textContent || block.content?.[0]?.textContent || '';
            md += `### ${title}\n\n`;
          } else if (block.type === 'paragraph' || block.type === 'bullet') {
            const text = block.content?.[0]?.textContent || block.content || '';
            if (text) {
              md += `- ${text}\n\n`;
            }
          }
        });
      } else {
        // Legacy format (object with sections)
        for (const [sectionName, sectionData] of Object.entries(summary)) {
          if (sectionData && typeof sectionData === 'object') {
            md += `### ${sectionName}\n\n`;
            
            const blocks = (sectionData as any).blocks || [];
            if (Array.isArray(blocks)) {
              blocks.forEach((block: any) => {
                const content = block.content || block.text || '';
                if (content) {
                  md += `- ${content}\n\n`;
                }
              });
            }
          }
        }
      }
    }

    return md;
  };

  const downloadFile = (content: string, filename: string) => {
    const blob = new Blob([content], { type: 'text/markdown' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.click();
    URL.revokeObjectURL(url);
    
    toast.success('Transcrição exportada com sucesso!');
  };

  const previewMarkdown = generateMarkdown();

  const handleExport = async () => {
    setIsExporting(true);
    try {
      const sourceTranscripts = allTranscripts ?? (await fetchAllForExport());
      downloadFile(generateMarkdown(sourceTranscripts), `${meetingTitle || 'transcricao'}_${new Date().toISOString().split('T')[0]}.md`);
      onOpenChange(false);
    } catch (error) {
      console.error('Error exporting transcript:', error);
      toast.error('Erro ao exportar transcrição');
    } finally {
      setIsExporting(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-4xl w-full max-h-[80vh] overflow-hidden flex flex-col">
        <DialogHeader className="pb-4 border-b">
          <DialogTitle className="text-xl">Exportar Transcrição</DialogTitle>
        </DialogHeader>

        {/* Options */}
        <div className="py-4">
          <div 
            className="flex items-center space-x-2 mb-4 cursor-pointer"
            onClick={() => setIncludeSummary(!includeSummary)}
          >
            <div className={`w-5 h-5 border-2 rounded flex items-center justify-center ${includeSummary ? 'bg-blue-600 border-blue-600' : 'border-gray-300'}`}>
              {includeSummary && (
                <svg xmlns="http://www.w3.org/2000/svg" className="h-3 w-3 text-white" viewBox="0 0 20 20" fill="currentColor">
                  <path fillRule="evenodd" d="M16.707 5.293a1 1 0 010 1.414l-8 8a1 1 0 01-1.414 0l-4-4a1 1 0 011.414-1.414L8 12.586l7.293-7.293a1 1 0 011.414 0z" clipRule="evenodd" />
                </svg>
              )}
            </div>
            <Label htmlFor="include-summary" className="text-sm font-normal cursor-pointer">
              Incluir Resumo da Reunião na exportação
            </Label>
          </div>

          <p className="text-xs text-gray-500 mb-2">
            Arquivo será salvo como arquivo .md (Markdown)
          </p>
        </div>

        {/* Preview */}
        <div className="flex-1 overflow-y-auto bg-gray-50 rounded-md p-4 mb-4">
          <pre className="text-xs whitespace-pre-wrap font-mono text-gray-700">
            {previewMarkdown.substring(0, 3000)}
            {previewMarkdown.length > 3000 && '\n\n... (preview truncado)'}
          </pre>
        </div>

        {/* Footer */}
        <DialogFooter className="border-t pt-4">
          <Button variant="outline" onClick={() => onOpenChange(false)} disabled={isExporting}>
            Cancelar
          </Button>
          <Button 
            onClick={handleExport}
            disabled={isExporting || isLoadingAll || transcripts.length === 0}
            className="bg-blue-600 hover:bg-blue-700"
          >
            <Download className="mr-2 h-4 w-4" />
            {isExporting || isLoadingAll ? 'Exportando...' : 'Baixar Arquivo MD'}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

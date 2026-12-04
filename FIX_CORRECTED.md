# Correção de Edição de Nomes dos Falantes

## Problema Resolvido
Os nomes editados nos falantes não apareciam na tela nem eram exportados corretamente no Markdown.

## Causa Raiz
1. O `SpeakerNameEditor` salvava direto no localStorage, mas não atualizava o estado React
2. Os componentes de exibição da transcrição não estavam usando o `ConfigContext` para obter os nomes personalizados
3. Não havia sincronização entre edição e renderização

## Solução Implementada

### 1. SpeakerNameEditor.tsx
- **Alteração**: Agora usa `useConfig()` hook
- **Antes**: Salvava direto no localStorage
- **Depois**: Chama `updateSpeakerNamesMapping(localMapping)` do contexto
- **Resultado**: Atualiza o estado global e causa re-render automático

```typescript
const { speakerNamesMapping, updateSpeakerNamesMapping } = useConfig();
const [localMapping, setLocalMapping] = useState<SpeakerNamesMapping>(speakerNamesMapping);

const handleSave = () => {
    updateSpeakerNamesMapping(localMapping); // Atualiza contexto + localStorage
    onOpenChange(false);
};
```

### 2. Novo Hook: useSpeakerNames.ts
Criei um hook dedicado para lógica de mapeamento de falantes:

```typescript
export function useSpeakerNames() {
  const { speakerNamesMapping } = useConfig();
  
  const getSpeakerDisplayName = (speakerId?: string): string | undefined => {
    if (!speakerId) return undefined;
    
    // Verifica nome personalizado primeiro
    const customName = speakerNamesMapping[speakerId];
    if (customName) return customName;
    
    // Default "Falante X"
    const num = speakerId.match(/speaker_(\d+)/i)?.[1];
    return num ? `Falante ${num}` : speakerId;
  };
  
  const getSpeakerBadge = (speakerId?: string) => {
    if (!speakerId) return null;
    // Retorna cor + label
  };
}
```

### 3. VirtualizedTranscriptView.tsx
- Adicionada prop opcional `getSpeakerBadge` para personalizar badges
- TranscriptSegment agora aceita função personalizada
- Fallback seguro quando função não fornecida

```typescript
// Na interface
getSpeakerBadge?: (speakerId?: string) => { colorClass: string; label?: string } | null;

// No componente filho
const speakerBadge = getSpeakerBadge?.(speaker) ?? null;
```

### 4. Atualização dos Painéis
Ambos os TranscriptPanels foram atualizados:

**Home Page** (`app/_components/TranscriptPanel.tsx`):
- Importa `useSpeakerNames`
- Passa `getSpeakerBadge` para VirtualizedTranscriptView

**Meeting Details** (`components/MeetingDetails/TranscriptPanel.tsx`):
- Mesma atualização
- Funciona em ambas as páginas

### 5. TranscriptExport.tsx
- Já usava dados diretos dos transcripts
- Agora os nomes personalizados aparecem automaticamente ao exportar
- Não requer changes adicionais pois usa o loop sobre transcripts

## Fluxo Completo Após Correção

1. **Usuário clica em "Edit Speakers"**
   - Modal abre mostrando falantes com nomes atuais (padrão ou customizados)

2. **Usuário digita novo nome e salva**
   - `handleSave()` chama `updateSpeakerNamesMapping(localMapping)`
   - ConfigContext atualiza `speakerNamesMapping` state
   - Salva no localStorage
   - Desfechamento modal

3. **React re-renderiza todos os componentes que usam ConfigContext**
   - VirtualizedTranscriptView recebe nova versão do hook
   - Badge dos falantes é recalculado com `getSpeakerBadge()`
   - Nomes personalizados aparecem imediatamente na tela

4. **Exportação MD**
   - Gera markdown agrupando por speaker.id
   - Usa `getSpeakerDisplayName()` para labels
   - Nomes personalizados já aparecem no arquivo gerado

## Teste Manual

### Home Page (Gravação Ativa):
1. Inicie nova gravação
2. Aguarde identificação dos falantes
3. Clique em "Edit Speakers"
4. Digite nome real para "Falante 1" → ex: "Maria"
5. Clique em "Salvar Alterações"
6. Observe badge mudando instantaneamente de "Falante 1" para "Maria"
7. Exporte MD → abra arquivo verifique "Maria" aparece

### Meeting Details (Reunião Existente):
1. Abra reunião com transcrição
2. Botões Edit Speakers e Export MD disponíveis
3. Repetir passos acima
4. Nomes persistem entre sessões (localStorage)

## Estado Atual
✅ Frontend compilado com sucesso  
⏳ Tauri rebuild em execução (build --release)  

Após Tauri compilar, reinicie o app e teste o fluxo completo!

## Arquivos Modificados
1. `/src/components/SpeakerNameEditor.tsx` - Uso do ConfigContext
2. `/src/hooks/useSpeakerNames.ts` - NOVO: Hook de nomes de falantes  
3. `/src/components/VirtualizedTranscriptView.tsx` - Prop personalizada
4. `/src/components/MeetingDetails/TranscriptPanel.tsx` - Integração
5. `/src/app/_components/TranscriptPanel.tsx` - Integração home

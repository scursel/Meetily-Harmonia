# Guia de Teste - Novas Funcionalidades

## Funcionalidades Implementadas (Fase 1 ✅)

### 1. Botão "Edit Speakers" - Identificação de Falantes

**Onde encontrar:** TranscriptPanel (parte superior da tela de transcrição)

**Como testar:**
1. Inicie uma nova reunião ou use uma reunião gravada anteriormente
2. Certifique-se que há falantes identificados (deve aparecer o botão)
3. Clique em **"Edit Speakers"**
4. Uma janela se abrirá listando todos os falantes detectados
5. Para cada falante, você verá:
   - Um badge colorido com o número do falante (ex: "Falante 1")
   - Um campo de texto para editar o nome
6. Digite nomes personalizados (ex: "Maria", "João", "Carlos")
7. Clique em **"Salvar Alterações"**
8. **Verificação:** Os nomes personalizados devem aparecer automaticamente nas transcrições

**Comportamento esperado:**
- Nomes são persistidos localmente (localStorage)
- Se fechar e reabrir, os nomes devem estar lá
- Cores diferentes mantidas por falante
- Voltar ao padrão: clique em **"Restaurar Padrões"**

### 2. Botão "Export MD" - Exportação para Markdown

**Onde encontrar:** TranscriptPanel, próximo ao botão "Copy"

**Como testar:**
1. Tenha uma transcrição preenchida
2. Clique em **"Export MD"**
3. Janela de exportação aparecerá com:
   - Checkbox opcional para incluir resumo (se disponível)
   - Preview completo do conteúdo Markdown
4. Clique em **"Baixar Arquivo MD"**
5. O arquivo será baixado automaticamente na pasta Downloads
6. **Arquivo formatado como:** `transcricao_NOME_REUNIAO_2026-10-15.md`

**Formato do arquivo gerado:**
```markdown
# Nome da Reunião
**Data:** 15 de outubro de 2026 14:30

---

## Falante 1

- **[00:05]:** Primeira frase dita pelo primeiro falante
- **[00:12]:** Segunda frase do mesmo falante

## Falante 2

- **[00:20]:** Primeiramente dito pelo segundo falante
- **[00:28]:** Continuação...

## Falante 3

- **[00:35]:** Terceira pessoa falando...
```

**Recursos do formato:**
- Timestamps em [MM:SS] relativos ao início da gravação
- Organizado por falantes
- Pronto para copiar/colar em documentos ou enviar por email

## Instruções de Execução

### Modo Desenvolvimento

```bash
cd D:\Transcriber\meetily-repo\frontend

# Build do frontend (primeira execução)
npm run build

# Ou apenas desenvolvimento
npm run dev
```

### Executar Aplicação Desktop

```bash
cd D:\Transcriber\meetily-repo\frontend\src-tauri

# No Windows
cargo run --bin meetily

# Ou via cargo tauri CLI (se instalado)
cargo tauri dev
```

## Checklist de Testes

### Edição de Nomes dos Falantes
- [ ] Botão aparece quando há falantes detectados
- [ ] Modal abre corretamente
- [ ] Todos os falantes listados
- [ ] Posso editar cada nome
- [ ] "Salvar Alterações" funciona
- [ ] Nomes persistem após fechamento
- [ ] "Restaurar Padrões" funciona
- [ ] Nomes aparecem visualmente na transcrição
- [ ] Cores distintas por falante

### Exportação Markdown
- [ ] Botão aparece sempre que há transcrição
- [ ] Modal de exportação abre
- [ ] Preview mostra conteúdo correto
- [ ] Download do arquivo funciona
- [ ] Timestamps formatados corretamente [MM:SS]
- [ ] Organização por falantes correta
- [ ] Data gerada corretamente
- [ ] Nome de arquivo apropriado

### Cenários de Borda
- [ ] Nenhum falante detectado (botão não aparece)
- [ ] Apenas 1 falante
- [ ] Muitos falantes (3+)
- [ ] Transcrição vazia (export bloqueado)
- [ ] Nomes muito longos
- [ ] Caracteres especiais nos nomes
- [ ] Persistência após reinicialização do app

## Problemas Comuns e Soluções

### Botão "Edit Speakers" não aparece
**Causa:** Não há falantes detectados na transcrição  
**Solução:** Use diarização durante a gravação ou verifique dados de reunião existente

### Exportação não inicia download
**Causa:** Bloqueador de popups ou permissões  
**Solução:** Permitir downloads automáticos no navegador

### Nomes não persistem
**Causa:** localStorage limpo ou problema no Context API  
**Solução:** Verifique console por erros, tente limpar cache

## Feedback Solicitado

Por favor, teste as funcionalidades e informe:

1. **UX/UI:**
   - Os botões estão visíveis e intuitivos?
   - O modal de edição é fácil de usar?
   - O preview ajuda a entender o output?

2. **Funcionalidade:**
   - Nomes personalizados funcionam como esperado?
   - Exportação gera arquivo útil?
   - Algum bug encontrado?

3. **Performance:**
   - Abertura de modais rápida?
   - Exportação ágil mesmo com muita transcrição?

4. **Melhorias sugeridas:**
   - Quais features faltam?
   - Como melhorar a UX?

## Próximas Fases (Planejadas)

Após aprovação da Fase 1, implementaremos:

### Fase 2: Configurações Melhoradas
- Toggles para habilitar/desabilitar funções
- Display claro do modelo de transcrição atual
- Seleção de outros modelos
- Preferências visuais

### Fase 3: Hardware Selection
- Detecção automática de CPUs/GPUs
- Mostrar memória disponível
- Seleção manual de processador
- Integração completa backend/frontend

## Contato

Para relatar bugs ou solicitar melhorias, anote em detalhes:
- O que estava fazendo
- O que esperava que acontecesse
- O que realmente aconteceu
- Capturas de tela (se aplicável)

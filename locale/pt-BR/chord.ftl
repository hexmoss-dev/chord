window-title = Editor de texto
about-summary = Editar arquivos de texto
translator-credits = sachesi

untitled-document = Documento sem título
editor-accessible-name = Editor de documentos
empty-title = Criar ou abrir um documento
empty-description = Crie um novo documento de texto ou abra um arquivo existente.

action-new-document = Novo documento
action-new-window = Nova janela
action-open = Abrir
action-open-ellipsis = Abrir…
action-save = Salvar
action-save-as = Salvar como…
action-close-tab = Fechar aba
action-close-others = Fechar outras abas
action-move-to-new-window = Mover para nova janela
action-reload = Recarregar
action-undo = Desfazer
action-redo = Refazer
action-cut = Recortar
action-copy = Copiar
action-paste = Colar
action-select-all = Selecionar tudo
action-find = Localizar
action-find-replace = Localizar e substituir
action-go-to-line = Ir para a linha…
action-wrap-text = Quebrar texto
action-show-line-numbers = Mostrar números de linha
action-preferences = Preferências
menu-file = Arquivo
menu-edit = Editar
menu-view = Visualizar
menu-window = Janela
action-cancel = Cancelar
action-discard = Descartar
action-discard-all = Descartar tudo
action-save-all = Salvar tudo
action-replace = Substituir
action-replace-all = Substituir tudo
action-go = Ir
action-close-search = Fechar busca
action-previous-match = Ocorrência anterior
action-next-match = Próxima ocorrência
action-toggle-replace = Alternar substituição
action-match-case = Diferenciar maiúsculas
action-whole-words = Palavras inteiras
action-regex = Expressões regulares

dialog-open-files = Abrir arquivos
dialog-filter-text = Arquivos de texto
dialog-filter-all = Todos os arquivos
dialog-save-as = Salvar como

notice-file-changed = O arquivo foi alterado no disco
notice-file-changed-unsaved = O arquivo foi alterado no disco; recarregar descartará suas alterações
notice-file-deleted = O arquivo não está mais no disco; salvar o gravará novamente
notice-lossy-utf8 = Partes deste arquivo não são UTF-8 válido e exibem caracteres de substituição; salvar os gravará como exibidos

error-open-file = Não foi possível abrir “{ $name }”: { $reason }
error-save-file = Não foi possível salvar “{ $name }”: { $reason }
error-reload-file = Não foi possível recarregar “{ $name }”: { $reason }
error-chooser = Falha no seletor de arquivos: { $reason }

alert-save-changes-title = Salvar alterações?
alert-save-changes-single = “{ $name }” tem alterações não salvas. Fechar sem salvar fará com que sejam perdidas.
alert-save-changes-many =
    { $count ->
        [one] { $count } documento tem alterações não salvas. Fechar sem salvar fará com que sejam perdidas.
       *[other] { $count } documentos têm alterações não salvas. Fechar sem salvar fará com que sejam perdidas.
    }

alert-overwrite-title = Substituir o arquivo no disco?
alert-overwrite-body = “{ $name }” foi alterado por outro programa depois de aberto aqui. Salvar substituirá essas alterações.

goto-title = Ir para a linha
goto-hint = O cursor está na linha { $line } de { $total }.
goto-placeholder = Linha ou linha:coluna
goto-invalid = Insira um número de linha positivo ou linha:coluna.

search-find-placeholder = Localizar
search-replace-placeholder = Substituir
search-no-results = Nenhum resultado
search-invalid-regex = Expressão regular inválida
search-match-of = { $current } de { $total }
search-results-count =
    { $count ->
        [one] { $count } resultado
       *[other] { $count } resultados
    }

status-line-col = Lin { $line }, Col { $col }
status-spaces = Espaços: { $width }
status-tabs = Tabulações: { $width }
status-zoom = { $percent }%

prefs-title = Preferências
prefs-page-editor = Editor
prefs-section-font = Fonte
prefs-font-family = Fonte do editor
prefs-font-family-subtitle = Fonte monoespaçada usada na exibição de texto
prefs-font-size = Tamanho da fonte
prefs-font-size-subtitle = Tamanho base do texto em pontos
prefs-section-display = Exibição
prefs-show-line-numbers = Mostrar números de linha
prefs-highlight-current-line = Destacar linha atual
prefs-wrap-text = Quebrar texto
prefs-shade-alternate-lines = Sombrear linhas alternadas
prefs-section-indentation = Recuo
prefs-tab-width = Largura da tabulação
prefs-insert-spaces = Inserir espaços em vez de tabulações
prefs-insert-spaces-subtitle = Makefiles sempre usam tabulações, pois o make exige isso
prefs-auto-indent = Recuo automático
prefs-auto-indent-subtitle = Iniciar uma nova linha com o mesmo recuo da anterior

shortcuts-documents = Documentos
shortcuts-editing = Edição
shortcuts-view = Visualizar
shortcuts-general = Geral
shortcut-next-tab = Próximo documento
shortcut-previous-tab = Documento anterior
shortcut-find-next = Próxima ocorrência
shortcut-find-previous = Ocorrência anterior
shortcut-zoom-in = Ampliar
shortcut-zoom-out = Reduzir
shortcut-zoom-reset = Tamanho normal
shortcut-close-window = Fechar janela
shortcut-quit = Sair

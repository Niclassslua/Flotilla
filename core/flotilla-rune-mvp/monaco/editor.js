'use strict';

require.config({ paths: { vs: './vs' } });
require(['vs/editor/editor.main'], () => {
    monaco.editor.defineTheme('flotillaDark', {
        base: 'vs-dark',
        inherit: true,
        rules: [
            { token: 'keyword', foreground: 'f55c29', fontStyle: 'bold' },
            { token: 'comment', foreground: '78788a', fontStyle: 'italic' },
            { token: 'string', foreground: '30c7a4' },
            { token: 'number', foreground: '42b8e6' },
            { token: 'type', foreground: '42b8e6' },
        ],
        colors: {
            'editor.background': '#0a0a0c',
            'editor.foreground': '#f0f0f2',
            'editorLineNumber.foreground': '#50505a',
            'editorLineNumber.activeForeground': '#a0a0aa',
            'editor.lineHighlightBackground': '#141418',
            'editorCursor.foreground': '#f55c29',
            'editorWhitespace.foreground': '#282830',
        },
    });

    const editor = monaco.editor.create(document.getElementById('editor'), {
        model: null,
        theme: 'flotillaDark',
        fontSize: 13,
        fontFamily: 'monospace',
        minimap: { enabled: true },
        scrollBeyondLastLine: false,
        automaticLayout: true,
        renderWhitespace: 'selection',
        tabSize: 4,
    });
    let documentId;

    function sendDocument(type) {
        const model = editor.getModel();
        if (model) {
            window.flotillaEditor.emit({ type, documentId, content: model.getValue(monaco.editor.EndOfLinePreference.TextDefined, true) });
        }
    }

    editor.onDidChangeModelContent(() => sendDocument('change'));
    editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => sendDocument('save'));
    window.flotillaEditor.onCommand(command => {
        switch (command.type) {
            case 'open': {
                const previous = editor.getModel();
                documentId = command.documentId;
                const model = monaco.editor.createModel(command.content, command.language);
                editor.setModel(model);
                previous?.dispose();
                window.flotillaEditor.emit({ type: 'opened', documentId });
                break;
            }
            case 'save':
                if (documentId === command.documentId) sendDocument('save');
                break;
            case 'focus':
                editor.focus();
                break;
            case 'blur':
                document.activeElement?.blur();
                break;
        }
    });
    window.flotillaEditor.emit({ type: 'ready' });
}, error => {
    window.flotillaEditor.emit({ type: 'error', message: String(error) });
});

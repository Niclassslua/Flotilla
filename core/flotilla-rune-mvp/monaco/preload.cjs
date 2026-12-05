'use strict';

const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('flotillaEditor', {
    onCommand: callback => ipcRenderer.on('flotilla:command', (_event, command) => callback(command)),
    emit: event => ipcRenderer.send('flotilla:event', event),
});

'use strict';

const { app, BrowserWindow, ipcMain, net, protocol } = require('electron');
const { join, resolve, sep } = require('node:path');
const { pathToFileURL } = require('node:url');
const { createInterface } = require('node:readline');

const MAX_DIMENSION = 4096;
const scheme = 'flotilla-editor';
protocol.registerSchemesAsPrivileged([
    { scheme, privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true } },
]);
let window;
let rendererReady = false;
let outputBusy = false;
let latestFrame;
const messages = [];

function flush() {
    if (outputBusy) return;
    const message = messages.shift() ?? latestFrame;
    if (!message) return;
    if (message === latestFrame) latestFrame = undefined;
    const header = Buffer.from(JSON.stringify(message.event));
    const prefix = Buffer.alloc(4);
    prefix.writeUInt32LE(header.length);
    outputBusy = true;
    process.stdout.write(Buffer.concat([prefix, header, message.pixels ?? Buffer.alloc(0)]), () => {
        outputBusy = false;
        flush();
    });
}

function send(event) {
    messages.push({ event });
    flush();
}

function fail(error) {
    send({ type: 'error', message: String(error) });
}

async function setup() {
    protocol.handle(scheme, request => {
        const url = new URL(request.url);
        const relative = decodeURIComponent(url.pathname).slice(1);
        const asset = resolve(__dirname, relative);
        if (url.hostname !== 'app' || !asset.startsWith(__dirname + sep) ||
            !(relative === 'editor.html' || relative === 'editor.js' || relative.startsWith('vs/'))) {
            return new Response(null, { status: 404 });
        }
        return net.fetch(pathToFileURL(asset).href);
    });
    window = new BrowserWindow({
        width: 640,
        height: 480,
        show: false,
        backgroundColor: '#0a0a0c',
        webPreferences: {
            offscreen: { deviceScaleFactor: 1 },
            sandbox: true,
            contextIsolation: true,
            nodeIntegration: false,
            backgroundThrottling: false,
            preload: join(__dirname, 'preload.cjs'),
        },
    });
    const web = window.webContents;
    web.setFrameRate(30);
    web.setWindowOpenHandler(() => ({ action: 'deny' }));
    web.on('will-navigate', event => event.preventDefault());
    web.on('render-process-gone', (_event, details) => fail(`Editor renderer exited: ${details.reason}`));
    ipcMain.on('flotilla:event', (event, payload) => {
        if (event.sender !== web || event.senderFrame !== web.mainFrame) return;
        if (payload.type === 'ready') rendererReady = true;
        send(payload);
    });
    web.on('paint', (_event, _dirty, image) => {
        if (!rendererReady) return;
        const { width, height } = image.getSize();
        if (!width || !height || width > MAX_DIMENSION || height > MAX_DIMENSION) return;
        const pixels = image.toBitmap();
        if (pixels.length !== width * height * 4) return;
        latestFrame = { event: { type: 'frame', width, height }, pixels };
        flush();
    });

    const commands = createInterface({ input: process.stdin, crlfDelay: Infinity });
    commands.on('line', line => {
        try {
            const command = JSON.parse(line);
            switch (command.type) {
                case 'resize': {
                    const width = Math.min(MAX_DIMENSION, Math.max(1, Math.round(command.width)));
                    const height = Math.min(MAX_DIMENSION, Math.max(1, Math.round(command.height)));
                    window.setContentSize(width, height);
                    break;
                }
                case 'pause':
                    web.stopPainting();
                    break;
                case 'open':
                    web.startPainting();
                    web.send('flotilla:command', command);
                    break;
                case 'save':
                case 'focus':
                case 'blur':
                    web.send('flotilla:command', command);
                    break;
                case 'input':
                    web.sendInputEvent(command.event);
                    break;
                case 'text':
                    web.insertText(command.text);
                    break;
                case 'clipboard':
                    if (command.action === 'cut') web.cut();
                    if (command.action === 'copy') web.copy();
                    if (command.action === 'paste') web.paste();
                    break;
                default:
                    throw new Error('Unsupported editor command');
            }
        } catch (error) {
            fail(error);
        }
    });
    commands.on('close', () => app.quit());
    await window.loadURL(`${scheme}://app/editor.html`);
}

app.whenReady().then(setup).catch(fail);

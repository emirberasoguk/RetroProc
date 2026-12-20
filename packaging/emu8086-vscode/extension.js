// Starts emu8086-lsp and emu8086-dap; everything else happens in those two programs.
const vscode = require('vscode');
const { LanguageClient } = require('vscode-languageclient/node');

let client;

const setting = (name) => vscode.workspace.getConfiguration('emu8086').get(name);

async function startServer() {
  const command = setting('lspPath');
  client = new LanguageClient(
    'emu8086',
    'emu8086 Language Server',
    { command, args: ['--locale', setting('locale')] },
    { documentSelector: [{ language: 'asm8086' }] },
  );
  try {
    await client.start();
  } catch (e) {
    client = undefined;
    vscode.window.showErrorMessage(`emu8086: could not start "${command}" (${e.message}). See the setting emu8086.lspPath.`);
  }
}

async function stopServer() {
  const old = client;
  client = undefined;
  await old?.stop();
}

async function restartServer() {
  await stopServer();
  await startServer();
}

async function activate(context) {
  context.subscriptions.push(
    vscode.commands.registerCommand('emu8086.restartServer', restartServer),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration('emu8086.lspPath') || e.affectsConfiguration('emu8086.locale')) {
        return restartServer();
      }
    }),
    vscode.debug.registerDebugConfigurationProvider('emu8086', {
      // F5 without a launch.json: debug the open file.
      resolveDebugConfiguration(_folder, config) {
        if (!config.type && !config.request && vscode.window.activeTextEditor?.document.languageId === 'asm8086') {
          return { type: 'emu8086', request: 'launch', name: 'Debug 8086 program', program: '${file}' };
        }
        return config;
      },
    }),
    vscode.debug.registerDebugAdapterDescriptorFactory('emu8086', {
      createDebugAdapterDescriptor({ configuration }) {
        // Without a port, "attach" opens a saved state in a new adapter.
        return configuration.port
          ? new vscode.DebugAdapterServer(configuration.port, '127.0.0.1')
          : new vscode.DebugAdapterExecutable(setting('dapPath'), []);
      },
    }),
  );
  await startServer();
}

module.exports = { activate, deactivate: stopServer };

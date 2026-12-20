// Starts retroproc-lsp and retroproc-dap; everything else happens in those two programs.
const vscode = require('vscode');
const { LanguageClient } = require('vscode-languageclient/node');

let client;

const setting = (name) => vscode.workspace.getConfiguration('retroproc').get(name);

async function startServer() {
  const command = setting('lspPath');
  client = new LanguageClient(
    'retroproc',
    'RetroProc Language Server',
    { command, args: ['--locale', setting('locale')] },
    { documentSelector: [{ language: 'asm8086' }] },
  );
  try {
    await client.start();
  } catch (e) {
    client = undefined;
    vscode.window.showErrorMessage(`RetroProc: could not start "${command}" (${e.message}). See the setting retroproc.lspPath.`);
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
    vscode.commands.registerCommand('retroproc.restartServer', restartServer),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration('retroproc.lspPath') || e.affectsConfiguration('retroproc.locale')) {
        return restartServer();
      }
    }),
    vscode.debug.registerDebugConfigurationProvider('retroproc', {
      // F5 without a launch.json: debug the open file.
      resolveDebugConfiguration(_folder, config) {
        if (!config.type && !config.request && vscode.window.activeTextEditor?.document.languageId === 'asm8086') {
          return { type: 'retroproc', request: 'launch', name: 'Debug 8086 program', program: '${file}' };
        }
        return config;
      },
    }),
    vscode.debug.registerDebugAdapterDescriptorFactory('retroproc', {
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

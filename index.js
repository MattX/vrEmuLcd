const fs = require('fs');
const path = require('path');

require('./src/vrEmuLcd.js');

const wasmPath = path.join(__dirname, 'bin', 'vrEmuLcdWasm.wasm');
const moduleConfig = globalThis.vrEmuLcdModule || {};
const previousLocateFile = moduleConfig.locateFile;

moduleConfig.wasmBinary = fs.readFileSync(wasmPath);
moduleConfig.locateFile = (file, scriptDirectory) => {
  if (file.endsWith('.wasm')) {
    return wasmPath;
  }

  if (typeof previousLocateFile === 'function') {
    return previousLocateFile(file, scriptDirectory);
  }

  return `${scriptDirectory || ''}${file}`;
};

globalThis.vrEmuLcdModule = moduleConfig;

require('./bin/vrEmuLcdWasm.js');

module.exports = globalThis.vrEmuLcd;

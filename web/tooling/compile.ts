import { fileURLToPath } from "node:url";

import ts from "typescript";

const web = fileURLToPath(new URL("..", import.meta.url));

function appOptions(): ts.CompilerOptions {
  const config = ts.getParsedCommandLineOfConfigFile(`${web}tsconfig.app.json`, undefined, {
    ...ts.sys,
    onUnRecoverableConfigFileDiagnostic: (diagnostic) => {
      throw new Error(ts.flattenDiagnosticMessageText(diagnostic.messageText, "\n"));
    },
  });
  if (config === undefined) throw new Error("tsconfig.app.json is missing");
  return config.options;
}

/**
 * Type-checks `code` as if it were a module in `src/` and returns its error codes. It uses the
 * options of `tsconfig.app.json`, through the JS API of TypeScript 6 (`tsc` itself is version 7,
 * which has none).
 */
export function compileErrors(code: string): number[] {
  // A probe's shared declarations are not all used by each case.
  const options = { ...appOptions(), noUnusedLocals: false };
  const probe = `${web}src/__probe__.ts`;
  const disk = ts.createCompilerHost(options);
  const host: ts.CompilerHost = {
    ...disk,
    fileExists: (path) => path === probe || disk.fileExists(path),
    readFile: (path) => (path === probe ? code : disk.readFile(path)),
    getSourceFile: (path, target) =>
      path === probe ? ts.createSourceFile(path, code, target) : disk.getSourceFile(path, target),
  };
  const program = ts.createProgram([probe], options, host);
  return ts
    .getPreEmitDiagnostics(program, program.getSourceFile(probe))
    .map((diagnostic) => diagnostic.code);
}

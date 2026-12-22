// Bundles the Vue front end into web/dist, which the Rust binary embeds.
import {build, context} from 'esbuild';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {parse, compileScript} from '@vue/compiler-sfc';

const root = path.dirname(fileURLToPath(import.meta.url));
const outdir = path.join(root, 'dist');
const watching = process.argv.includes('--watch');

const vuePlugin = {
    name: 'vue-sfc',
    setup(build) {
        build.onLoad({filter: /\.vue$/}, async ({path: filename}) => {
            const source = await fs.promises.readFile(filename, 'utf8');
            const {descriptor, errors} = parse(source, {filename});
            if (errors.length) throw errors[0];
            const compiled = compileScript(descriptor, {id: filename, inlineTemplate: true});
            return {contents: compiled.content, loader: 'ts', resolveDir: path.dirname(filename), watchFiles: [filename]};
        });
    }
};

// The UI was written against the MyTools plugin bus. These aliases swap in the
// standalone HTTP bus and the vendored formatter without touching the UI sources.
const alias = {
    '@qping/plugin-bus/web': path.join(root, 'src/bus/webBus.ts'),
    '@qping/content-formatter': path.join(root, 'vendor/content-formatter/src/index.ts')
};

const options = {
    entryPoints: {
        main: 'src/web/main.ts',
        'response-formatter.worker': 'src/web/features/response/responseFormatter.worker.ts'
    },
    absWorkingDir: root,
    bundle: true,
    format: 'iife',
    target: 'es2024',
    outdir,
    alias,
    minify: !watching,
    plugins: [vuePlugin],
    define: {
        __VUE_OPTIONS_API__: 'false',
        __VUE_PROD_DEVTOOLS__: 'false',
        __VUE_PROD_HYDRATION_MISMATCH_DETAILS__: 'false',
        'process.env.NODE_ENV': '"production"'
    }
};

function copyStatic() {
    fs.mkdirSync(outdir, {recursive: true});
    fs.copyFileSync(path.join(root, 'src/web/index.html'), path.join(outdir, 'index.html'));
    fs.writeFileSync(path.join(outdir, 'style.css'),
        fs.readFileSync(path.join(root, 'src/web/style.css'), 'utf8') + '\n' + fs.readFileSync(path.join(root, 'src/bus/standalone.css'), 'utf8'));
    fs.cpSync(path.join(root, 'i18n/locales'), path.join(outdir, 'i18n'), {recursive: true});
}

if (watching) {
    copyStatic();
    const ctx = await context(options);
    await ctx.watch();
    fs.watch(path.join(root, 'src/web'), {recursive: true}, (_event, file) => {
        if (file === 'index.html' || file === 'style.css') copyStatic();
    });
    fs.watch(path.join(root, 'src/bus/standalone.css'), () => copyStatic());
    console.log('Watching web sources...');
} else {
    fs.rmSync(outdir, {recursive: true, force: true});
    await build(options);
    copyStatic();
}

// Runs inside an isolated QuickJS runtime. Only the JSON string `__input` enters; the
// result leaves as a JSON string in `globalThis.__output`. No host objects are exposed.
// The user's script replaces the __USER_SCRIPT__ marker as source, so top-level `await` works.
delete globalThis.eval;

const __crypto = (() => {
    const Sha256InitialState = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    const Sha256RoundConstants = [0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2];
    const Base64Alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
    const utf8 = text => Array.from(encodeURIComponent(String(text)).replace(/%([0-9A-F]{2})/g, (_, hex) => String.fromCharCode(parseInt(hex, 16))), char => char.charCodeAt(0));
    const rotate = (word, count) => word >>> count | word << (32 - count);

    function hash(data) {
        const padded = [...data, 0x80];
        while (padded.length % 64 !== 56) padded.push(0);
        const bitLength = data.length * 8;
        for (let shift = 7; shift >= 0; shift--) padded.push(Math.floor(bitLength / 2 ** (shift * 8)) & 0xff);
        const state = [...Sha256InitialState];
        for (let offset = 0; offset < padded.length; offset += 64) {
            const words = [];
            for (let i = 0; i < 16; i++) {
                let word = 0;
                for (let j = 0; j < 4; j++) word = word << 8 | padded[offset + i * 4 + j];
                words.push(word);
            }
            for (let i = 16; i < 64; i++) {
                const x = words[i - 15];
                const y = words[i - 2];
                const s0 = rotate(x, 7) ^ rotate(x, 18) ^ x >>> 3;
                const s1 = rotate(y, 17) ^ rotate(y, 19) ^ y >>> 10;
                words.push((words[i - 16] + s0 + words[i - 7] + s1) | 0);
            }
            let [a, b, c, d, e, f, g, h] = state;
            for (let i = 0; i < 64; i++) {
                const s1 = rotate(e, 6) ^ rotate(e, 11) ^ rotate(e, 25);
                const choose = e & f ^ ~e & g;
                const t1 = (h + s1 + choose + Sha256RoundConstants[i] + words[i]) | 0;
                const s0 = rotate(a, 2) ^ rotate(a, 13) ^ rotate(a, 22);
                const majority = a & b ^ a & c ^ b & c;
                h = g; g = f; f = e; e = (d + t1) | 0; d = c; c = b; b = a; a = (t1 + s0 + majority) | 0;
            }
            [a, b, c, d, e, f, g, h].forEach((word, i) => { state[i] = (state[i] + word) | 0; });
        }
        return state.flatMap(word => Array.from({length: 4}, (_, i) => word >>> ((3 - i) * 8) & 0xff));
    }

    const hex = bytes => bytes.map(byte => byte.toString(16).padStart(2, '0')).join('');
    return {
        sha256: text => hex(hash(utf8(text))),
        hmacSha256: (text, secret) => {
            let key = utf8(secret);
            if (key.length > 64) key = hash(key);
            while (key.length < 64) key.push(0);
            return hex(hash([...key.map(byte => byte ^ 0x5c), ...hash([...key.map(byte => byte ^ 0x36), ...utf8(text)])]));
        },
        base64: text => {
            const bytes = utf8(text);
            let result = '';
            for (let i = 0; i < bytes.length; i += 3) {
                const word = bytes[i] << 16 | (bytes[i + 1] || 0) << 8 | (bytes[i + 2] || 0);
                result += Base64Alphabet[word >>> 18] + Base64Alphabet[word >>> 12 & 63] + (i + 1 < bytes.length ? Base64Alphabet[word >>> 6 & 63] : '=') + (i + 2 < bytes.length ? Base64Alphabet[word & 63] : '=');
            }
            return result;
        },
    };
})();

async function __run(inputJson) {
    const input = JSON.parse(inputJson);
    const request = input.request;
    const variables = Object.assign(Object.create(null), input.variables);
    const logs = [];
    const tests = [];
    const stringify = v => typeof v === 'string' ? v : JSON.stringify(v);
    const log = (level, values) => {
        if (logs.length < input.logLimit) logs.push({phase: input.phase, level, text: values.map(stringify).join(' ').slice(0, input.logChars)});
    };
    const variableApi = {
        get: name => variables[name],
        set: (name, value) => { variables[String(name)] = String(value); },
        unset: name => { delete variables[name]; },
        has: name => Object.hasOwn(variables, name),
        toObject: () => ({...variables}),
        replaceIn: value => String(value).replace(/\{\{([^{}]+)\}\}/g, (_, name) => {
            if (name === '$timestamp') return String(Math.floor(Date.now() / 1000));
            if (name === '$randomInt') return String(Math.floor(Math.random() * 1001));
            if (!Object.hasOwn(variables, name)) throw new Error('Missing variable: ' + name);
            return variables[name];
        }),
    };
    const list = pairs => ({
        get: name => pairs.find(p => p.enabled && p.name.toLowerCase() === String(name).toLowerCase())?.value,
        has: name => pairs.some(p => p.enabled && p.name.toLowerCase() === String(name).toLowerCase()),
        add: p => pairs.push({name: String(p.key ?? p.name), value: String(p.value), enabled: true}),
        upsert: p => {
            const name = String(p.key ?? p.name);
            const old = pairs.find(item => item.name.toLowerCase() === name.toLowerCase());
            if (old) {
                old.value = String(p.value);
                old.enabled = true;
            } else pairs.push({name, value: String(p.value), enabled: true});
        },
        remove: name => {
            for (let i = pairs.length - 1; i >= 0; i--) if (pairs[i].name.toLowerCase() === String(name).toLowerCase()) pairs.splice(i, 1);
        },
        toObject: () => Object.fromEntries(pairs.filter(p => p.enabled).map(p => [p.name, p.value])),
    });

    function expect(actual) {
        let negate = false;
        let deep = false;
        const deepEqual = (a, b) => a === b || a !== null && b !== null && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b) && Object.keys(a).length === Object.keys(b).length && Object.keys(a).every(key => Object.hasOwn(b, key) && deepEqual(a[key], b[key]));
        const check = (passed, expected) => {
            if (negate ? passed : !passed) throw new Error('Expected ' + stringify(actual) + (negate ? ' not ' : ' ') + stringify(expected));
            negate = false;
            deep = false;
            return chain;
        };
        const chain = {
            equal: expected => check(deep ? deepEqual(actual, expected) : actual === expected, expected),
            eql: expected => check(deepEqual(actual, expected), expected),
            include: expected => check(typeof actual === 'string' || Array.isArray(actual) ? actual.includes(expected) : Object.hasOwn(actual, expected), expected),
            above: expected => check(actual > expected, expected),
            below: expected => check(actual < expected, expected),
            within: (minimum, maximum) => check(actual >= minimum && actual <= maximum, [minimum, maximum]),
            a: expected => check((Array.isArray(actual) ? 'array' : actual === null ? 'null' : typeof actual) === expected, expected),
            property: (name, ...value) => {
                check(actual != null && Object.hasOwn(actual, name) && (!value.length || actual[name] === value[0]), name);
                return expect(actual[name]);
            },
            match: pattern => check(pattern.test(actual), String(pattern)),
            lengthOf: length => check(actual?.length === length, length),
        };
        chain.an = chain.a;
        for (const name of ['to', 'be', 'have', 'and', 'that', 'is']) Object.defineProperty(chain, name, {get: () => chain});
        Object.defineProperty(chain, 'deep', {get: () => { deep = true; return chain; }});
        Object.defineProperty(chain, 'not', {get: () => { negate = !negate; return chain; }});
        for (const [name, value] of Object.entries({true: true, false: false, null: null, undefined: undefined})) {
            Object.defineProperty(chain, name, {get: () => check(actual === value, value)});
        }
        Object.defineProperty(chain, 'ok', {get: () => check(Boolean(actual), true)});
        return chain;
    }

    const response = input.response;
    const responseApi = response ? {
        code: response.status, status: response.statusText, responseTime: response.elapsedMs,
        headers: list(response.headers), text: () => input.responseText,
        json: () => JSON.parse(input.responseText),
        to: {have: {status: code => expect(response.status).equal(code)}},
    } : undefined;
    const setBodyText = text => {
        request.body.text = text;
        if (request.body.kind === 'none') request.body.kind = 'text';
    };
    const pm = {
        variables: variableApi, environment: variableApi, collectionVariables: variableApi,
        request: {
            get method() { return request.method; },
            set method(v) { request.method = String(v); },
            get url() { return request.url; },
            set url(v) { request.url = String(v); request.params = []; },
            headers: list(request.headers),
            body: {
                get raw() { return request.body.text; },
                set raw(v) { setBodyText(String(v)); },
                update: v => setBodyText(String(typeof v === 'string' ? v : v.raw)),
            },
        },
        response: responseApi, expect, crypto: __crypto,
        test: (name, callback) => {
            if (tests.length >= input.testLimit) throw new Error('Too many tests');
            const test = {name: String(name), passed: true, actual: '', expected: '', detail: ''};
            try {
                if (callback.constructor.name === 'AsyncFunction') throw new Error('Test callbacks must be synchronous');
                const result = callback();
                if (result && typeof result.then === 'function') {
                    result.catch(() => {});
                    throw new Error('Test callbacks must be synchronous');
                }
            } catch (error) {
                test.passed = false;
                test.detail = String(error.message || error).slice(0, input.logChars);
            }
            tests.push(test);
        },
    };
    const scriptConsole = Object.fromEntries(['log', 'info', 'warn', 'error', 'debug'].map(level => [level, (...values) => log(level, values)]));
    Object.assign(globalThis, {pm, console: scriptConsole});
    let error;
    try {
        await (async () => {
/*__USER_SCRIPT__*/
        })();
    } catch (failure) {
        error = String(failure && failure.message || failure);
    }
    return JSON.stringify({request, variables, logs, tests, error});
}

__run(__input).then(
    value => { globalThis.__output = value; },
    failure => { globalThis.__failure = String(failure && failure.message || failure); });

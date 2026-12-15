"use strict";
// Loaded before the trusted npm Pi 1.10.0 entry point. Its HTTP dispatcher
// installs undici again; never let that assignment remove our URL fence.
const destination = process.env.FM_SCOUTR_PI_DESTINATION;
const model = process.env.FM_SCOUTR_PI_MODEL;
const send = globalThis.fetch;
if (typeof send !== "function" || !/^http:\/\/127\.0\.0\.1:[1-9][0-9]{0,4}\/v1\/responses$/.test(destination) ||
    !model || new URL(destination).port === "") throw new Error("Missing Pi transport guard");
const pinned = async (input, init) => {
    const url = input instanceof URL ? input.href : input;
    if (url !== destination || init?.method?.toUpperCase() !== "POST" ||
        typeof init.body !== "string" || init.dispatcher || init.agent) {
        throw new Error("Unapproved Pi request");
    }
    let valid = false;
    try { valid = JSON.parse(init.body).model === model; } catch { /* fail closed */ }
    if (!valid) throw new Error("Unapproved Pi model");
    return send(destination, {...init, redirect: "error"});
};
Object.defineProperty(globalThis, "fetch", {
    configurable: false, enumerable: true, get: () => pinned, set: () => {},
});

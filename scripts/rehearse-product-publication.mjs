import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createHash, createPrivateKey, createPublicKey, sign } from "node:crypto";
import { createReadStream } from "node:fs";
import { copyFile, mkdtemp, open, rmdir, unlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { parseArgs, promisify } from "node:util";

const key = createPrivateKey({
    key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), Buffer.alloc(32, 37)]),
    format: "der",
    type: "pkcs8",
});
const required = ["probe", "asset", "source-sha", "asset-sha256", "format", "channel", "version", "installed-version"];
const { values } = parseArgs({
    options: {
        ...Object.fromEntries(required.map((name) => [name, { type: "string" }])),
        help: { type: "boolean" },
        "public-key": { type: "boolean" },
    },
});
if (values.help) {
    console.log("Build the product_publication_rehearsal example with the synthetic ALCOMD_RELEASE_PUBLIC_KEY_HEX printed by --public-key.");
    console.log(required.map((name) => "--"+name+" <value>").join(" "));
} else if (values["public-key"]) {
    console.log(Buffer.from(createPublicKey(key).export({ format: "jwk" }).x, "base64url").toString("hex"));
} else {
    for (const input of required) assert(values[input], "Missing --"+input);
    assert.match(values["source-sha"], /^[0-9a-f]{40}$/);
    assert.match(values["asset-sha256"], /^[0-9a-f]{64}$/);
    assert(["stable", "beta"].includes(values.channel), "Unknown publication channel");
    const platform = {
        inno: ["windows", "x86_64-pc-windows-msvc"],
        msi: ["windows", "x86_64-pc-windows-msvc"],
        deb: ["linux", "x86_64-unknown-linux-gnu"],
        appimage: ["linux", "x86_64-unknown-linux-gnu"],
    }[values.format];
    assert(platform, "This probe verifies Windows EXE/MSI and Linux DEB/AppImage package signatures");
    const [os, target] = platform;
    const asset = resolve(values.asset);
    const name = basename(asset);
    const hash = createHash("sha256");
    for await (const chunk of createReadStream(asset)) hash.update(chunk);
    const digest = hash.digest();
    assert.equal(digest.toString("hex"), values["asset-sha256"]);
    const signature = sign(null, Buffer.concat([
        Buffer.from("ALCOMD release asset v1\0"+name+"\0"), digest,
    ]), key).toString("hex");
    const directory = await mkdtemp(join(tmpdir(), "alcomd-publication-"));
    const catalog = join(directory, "manifest.json");
    const fixture = join(directory, name);
    try {
        const version = values.version;
        await writeFile(catalog, JSON.stringify({ releases: {
            [values.channel]: {
                version,
                publishedAt: new Date().toISOString(),
                assets: [{
                    platform: os, arch: "x86_64", format: values.format,
                    officialUrl: "https://github.com/ALCOMD/ALCOMD/releases/download/v"+version+"/"+name,
                    mirrorUrl: "https://gitee.com/example/alcomd-releases/releases/download/v"+version+"/"+name,
                    signature,
                }],
            },
        } }));
        const probe = promisify(execFile);
        const check = (file, installedVersion) => probe(resolve(values.probe), [
            "--catalog", catalog, "--asset", file, "--channel", values.channel, "--target", target,
            "--format", values.format, "--installed-version", installedVersion,
        ]);
        const { stdout } = await check(asset, values["installed-version"]);
        assert.deepEqual(JSON.parse(stdout), { version, sha256: digest.toString("hex") });
        await assert.rejects(check(asset, version), /no applicable release/);
        await copyFile(asset, fixture);
        const fd = await open(fixture, "r+");
        try {
            const byte = Buffer.alloc(1);
            assert.equal((await fd.read(byte, 0, 1, 0)).bytesRead, 1);
            byte[0] ^= 0xff;
            await fd.write(byte, 0, 1, 0);
        } finally {
            await fd.close();
        }
        await assert.rejects(check(fixture, values["installed-version"]), /signature is invalid/);
        console.log(JSON.stringify({ sourceSha: values["source-sha"], version, sha256: digest.toString("hex"),
            rejectedTampering: true, rejectedInstalledVersion: true }));
    } finally {
        for (const file of [catalog, fixture]) {
            await unlink(file).catch((error) => { if (error.code !== "ENOENT") throw error; });
        }
        await rmdir(directory);
    }
}

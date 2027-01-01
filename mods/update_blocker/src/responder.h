/*
 * responder.h: the updater's answers to version requests. No I/O, so test/responder_test.c can run it.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef VERSION_SPOOF_RESPONDER_H
#define VERSION_SPOOF_RESPONDER_H

#include <stdint.h>
#include <stdio.h>
#include <string.h>

/* A message between DJI's services on the goggles (duml_mb_logic in libduml_frwk.so), little endian:
 *   0 magic, 4 target machine, 6 target, 8 source, 10 source machine, 12 sequence, 14 attributes,
 *   16 command set << 16 | command, 20 payload length, 22 more attributes, 24 payload */
#define VS_MAGIC 0xdead1221u
#define VS_HEADER 24
#define VS_RELEASE_SIZE 129
#define VS_CHUNK 256
#define VS_MESSAGE_MAX (VS_HEADER + 9 + VS_CHUNK)
#define VS_CONFIG_HEADER 0xe0
#define VS_CONFIG_MAX 512
#define VS_FILE_MAX 16384
#define VS_UPDATER 0x1c05
#define VS_APP 0x0200
#define VS_PC 0x0a01
#define VS_REGISTER 0x82
#define VS_REGISTER_DEVICE 0x81
#define VS_REGISTRATION_SIZE 64
#define VS_HAS_INFO 2
#define VS_STAR 4
#define VS_NO_HANDLER 0xe0

/* A file from the goggles with the reported version in it, empty if there is none. */
typedef struct {
    uint8_t data[VS_FILE_MAX];
    size_t size;
} vs_file;

typedef struct {
    const char *board;         /* such as zv300 gl Ver.02, at most 16 characters, the first 5 the product */
    unsigned release[3];       /* such as 01.00.0900 */
    unsigned module[4];        /* the goggles' own module, such as 10.00.59.41 */
    const char *product;       /* such as ZV300 */
    unsigned flags;            /* VS_STAR on the N3 */
    const vs_file *config;     /* DJI's config of the installed release */
    const vs_file *info;       /* DJI's list of the installed modules */
} vs_firmware;

typedef struct {
    unsigned set, id, sender;
} vs_request;

static inline void vs_put16(uint8_t *p, unsigned v) {
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
}

static inline unsigned vs_get16(const uint8_t *p) { return p[0] | (unsigned)p[1] << 8; }

static inline void vs_put32(uint8_t *p, uint32_t v) {
    for (int i = 0; i < 4; i++) p[i] = (uint8_t)(v >> 8 * i);
}

static inline uint32_t vs_get32(const uint8_t *p) {
    return p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
}

/* Reads a version such as 10.00.69.07. 0 ok. */
static inline int vs_parse(const char *text, unsigned v[4]) {
    char end;
    return sscanf(text, "%2u.%2u.%2u.%2u%c", &v[0], &v[1], &v[2], &v[3], &end) == 4 ? 0 : -1;
}

static inline void vs_replace(vs_file *f, const char *from, const char *to) {
    const size_t n = strlen(from);
    if (!n || n != strlen(to)) return;
    for (size_t i = 0; i + n <= f->size; i++) {
        if (!memcmp(f->data + i, from, n)) memcpy(f->data + i, to, n);
    }
}

/* Copies the text after a mark, which must be as long as out has room for. 0 ok. */
static inline int vs_find(const vs_file *f, const char *mark, char *out, size_t size) {
    const size_t n = strlen(mark);
    for (size_t i = 0; i + n + size <= f->size; i++) {
        if (memcmp(f->data + i, mark, n) || f->data[i + n + size - 1] != '"') continue;
        memcpy(out, f->data + i + n, size - 1);
        out[size - 1] = 0;
        return 0;
    }
    return -1;
}

/* Whether a file is DJI's config of the reported release. */
static inline int vs_is_config_of(const vs_firmware *fw, const vs_file *f) {
    char release[11], text[16];
    snprintf(text, sizeof text, "%02u.%02u.%04u", fw->release[0] % 100, fw->release[1] % 100,
             fw->release[2] % 10000);
    return f->size > VS_CONFIG_HEADER && !memcmp(f->data, "IM*H", 4) &&
           vs_find(f, "formal=\"", release, sizeof release) == 0 && !strcmp(release, text);
}

/* Puts the reported version into DJI's files, in place of the installed one. They stay as they are if it
 * is the same: an edited config has no valid signature, which only Assistant checks. Without a config
 * that names both versions neither file is used. */
static inline void vs_report(const vs_firmware *fw, vs_file *config, vs_file *info) {
    char release[11], module[12], text[16], dotted[16];
    unsigned r[3];
    if (vs_find(config, "formal=\"", release, sizeof release) < 0 ||
        vs_find(config, "id=\"2805\" version=\"", module, sizeof module) < 0 ||
        sscanf(release, "%2u.%2u.%4u", &r[0], &r[1], &r[2]) != 3) {
        config->size = info->size = 0;
        return;
    }
    snprintf(text, sizeof text, "%02u.%02u.%04u", fw->release[0] % 100, fw->release[1] % 100,
             fw->release[2] % 10000);
    vs_replace(config, release, text);
    snprintf(dotted, sizeof dotted, "%02u.%02u.%02u.%02u", r[0] % 100, r[1] % 100, r[2] / 100 % 100, r[2] % 100);
    snprintf(text, sizeof text, "%02u.%02u.%02u.%02u", fw->release[0] % 100, fw->release[1] % 100,
             fw->release[2] / 100 % 100, fw->release[2] % 100);
    vs_replace(info, dotted, text);
    snprintf(text, sizeof text, "%02u.%02u.%02u.%02u", fw->module[0] % 100, fw->module[1] % 100,
             fw->module[2] % 100, fw->module[3] % 100);
    vs_replace(config, module, text);
    vs_replace(info, module, text);
}

/* For goggles without DJI's config: the reported release in DJI's container with one part and no signature,
 * which DJI Fly does not check, then the few fields that it needs. Returns its size. */
static inline size_t vs_config(const vs_firmware *fw, uint8_t out[VS_CONFIG_MAX]) {
    char release[16];
    snprintf(release, sizeof release, "%02u.%02u.%04u", fw->release[0] % 100, fw->release[1] % 100,
             fw->release[2] % 10000);
    memset(out, 0, VS_CONFIG_MAX);
    const int xml = snprintf((char *)out + VS_CONFIG_HEADER, VS_CONFIG_MAX - VS_CONFIG_HEADER,
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n"
        "<dji><device id=\"%.5s\"><firmware formal=\"%s\">"
        "<release version=\"%s\" antirollback=\"0\" enforce=\"0\"></release>"
        "</firmware></device></dji>\n", fw->board, release, release);
    memcpy(out, "IM*H", 4);
    vs_put32(out + 4, 2);
    vs_put32(out + 8, (uint32_t)(VS_CONFIG_HEADER + xml));
    vs_put32(out + 0x10, VS_CONFIG_HEADER);
    vs_put32(out + 0x18, (uint32_t)xml);
    vs_put32(out + 0x1c, (uint32_t)(VS_CONFIG_HEADER + xml));
    vs_put32(out + 0x9c, 1);
    vs_put32(out + 0xc8, (uint32_t)xml);
    return (size_t)(VS_CONFIG_HEADER + xml);
}

/* The part of a file that a request asks for: its size at 1, what is left after it at 5, the data at 9. */
static inline size_t vs_chunk(const uint8_t *data, size_t size, const uint8_t *in, uint8_t *out) {
    const uint32_t offset = vs_get32(in + 1), length = vs_get32(in + 5);
    size_t left = offset < size ? size - offset : 0;
    size_t n = length < VS_CHUNK ? length : VS_CHUNK;
    if (n > left) n = left;
    out[0] = 0;
    vs_put32(out + 1, (uint32_t)n);
    vs_put32(out + 5, (uint32_t)(left - n));
    if (n) memcpy(out + 9, data + offset, n);
    return 9 + n;
}

static inline size_t vs_payload(const vs_firmware *fw, const vs_request *rq, const uint8_t *in, size_t n, uint8_t *out) {
    if (rq->set == 0 && rq->id == 0x01) {
        const uint32_t v = fw->module[0] << 24 | fw->module[1] << 16 | fw->module[2] << 8 | fw->module[3];
        memset(out, 0, 31);
        out[1] = 0x12;
        memcpy(out + 2, fw->board, strnlen(fw->board, 16));
        vs_put32(out + 18, v);
        vs_put32(out + 22, v);
        vs_put32(out + 26, 0xc0000001);
        return 31;
    }
    if (rq->set == 0 && rq->id == 0x4f && n >= 9 && in[0] == 4) {
        memset(out, 0, VS_RELEASE_SIZE);
        vs_put32(out + 1, 4);
        out[9] = (uint8_t)(fw->release[2] % 100);
        out[10] = (uint8_t)(fw->release[2] / 100);
        out[11] = (uint8_t)fw->release[1];
        out[12] = (uint8_t)fw->release[0];
        return VS_RELEASE_SIZE;
    }
    if (rq->set == 0 && rq->id == 0x4f && n >= 9 && in[0] == 1) {
        uint8_t config[VS_CONFIG_MAX];
        if (fw->config && fw->config->size) return vs_chunk(fw->config->data, fw->config->size, in, out);
        return vs_chunk(config, vs_config(fw, config), in, out);
    }
    if (rq->set == 0 && rq->id == 0x4f && n >= 9 && in[0] == 5 && fw->info && fw->info->size) {
        return vs_chunk(fw->info->data, fw->info->size, in, out);
    }
    out[0] = VS_NO_HANDLER;
    return 1;
}

/* What the updater sends to DJI Fly and to Assistant every second. Both check for updates only after it: the
 * product at 0, the updater's address at 32 and 40, what it supports at 44. Returns its size. */
static inline int vs_registration(const vs_firmware *fw, unsigned receiver, unsigned sequence,
                                  uint8_t out[VS_MESSAGE_MAX]) {
    uint8_t *data = out + VS_HEADER;
    memset(out, 0, VS_HEADER + VS_REGISTRATION_SIZE);
    vs_put32(out, VS_MAGIC);
    vs_put16(out + 6, receiver);
    vs_put16(out + 8, VS_UPDATER);
    vs_put16(out + 12, sequence);
    vs_put16(out + 14, 0x40);
    vs_put32(out + 16, VS_REGISTER);
    vs_put16(out + 20, VS_REGISTRATION_SIZE);
    memcpy(data, fw->product, strnlen(fw->product, 31));
    vs_put32(data + 32, VS_UPDATER);
    vs_put32(data + 40, VS_UPDATER);
    data[44] = (uint8_t)(fw->flags | (fw->info && fw->info->size ? VS_HAS_INFO : 0));
    return VS_HEADER + VS_REGISTRATION_SIZE;
}

/* The Goggles 3 also register as a device, without flags. Assistant starts no update before that, or before a
 * registration with VS_STAR. */
static inline int vs_device_registration(const vs_firmware *fw, unsigned receiver, unsigned sequence,
                                         uint8_t out[VS_MESSAGE_MAX]) {
    const int size = vs_registration(fw, receiver, sequence, out);
    vs_put32(out + 16, VS_REGISTER_DEVICE);
    out[VS_HEADER + 44] = 0;
    return size;
}

/* The answer to one message, 0 if it gets none, -1 if it is not a valid one. */
static inline int vs_answer(const vs_firmware *fw, const uint8_t *in, size_t n, vs_request *rq,
                            uint8_t out[VS_MESSAGE_MAX]) {
    if (n < VS_HEADER || vs_get32(in) != VS_MAGIC) return -1;
    const size_t length = vs_get16(in + 20);
    if (n != VS_HEADER + length) return -1;
    const unsigned attributes = vs_get16(in + 14);
    const uint32_t command = vs_get32(in + 16);
    *rq = (vs_request){ command >> 16, command & 0xffff, vs_get16(in + 8) };
    if (vs_get16(in + 6) != VS_UPDATER || attributes & 0x80 || !(attributes & 0x60)) return 0;
    const size_t size = vs_payload(fw, rq, in + VS_HEADER, length, out + VS_HEADER);
    memcpy(out, in, VS_HEADER);
    vs_put16(out + 4, vs_get16(in + 10));
    vs_put16(out + 6, rq->sender);
    vs_put16(out + 8, VS_UPDATER);
    vs_put16(out + 10, vs_get16(in + 4));
    vs_put16(out + 14, (attributes & 0xf6f) | 0x80);
    vs_put16(out + 20, (unsigned)size);
    return (int)(VS_HEADER + size);
}

#endif

/* Android's properties, for test/load_test.c on a host: none is set. */
#include <stdint.h>
#include <stdbool.h>
#include <time.h>
#define PROP_VALUE_MAX 92
typedef struct prop_info prop_info;
static inline int __system_property_get(const char *n, char *v) { (void)n; v[0] = 0; return 0; }
static inline int __system_property_set(const char *n, const char *v) { (void)n; (void)v; return 0; }
static inline const prop_info *__system_property_find(const char *n) { (void)n; return 0; }
static inline bool __system_property_wait(const prop_info *p, uint32_t o, uint32_t *s, const struct timespec *t) { (void)p; (void)o; (void)s; (void)t; return false; }

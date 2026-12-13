/* Compatibilité : stpcpy (POSIX) manque sous Windows et reste masquée en C11 strict (glibc) ; ft8_lib l'utilise. */
#ifndef ONDELOG_COMPAT_H
#define ONDELOG_COMPAT_H
#include <string.h>
static inline char* ondelog_stpcpy(char* dst, const char* src)
{
    size_t n = strlen(src);
    memcpy(dst, src, n + 1);
    return dst + n;
}
#undef stpcpy
#define stpcpy ondelog_stpcpy
#endif

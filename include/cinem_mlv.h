/* Interface C du moteur cinem-mlv (bibliothèque libcinem_mlv_core.a).
 * Licence : GPL v2 ou ultérieure. */
#ifndef CINEM_MLV_H
#define CINEM_MLV_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct CinemMlv CinemMlv;

typedef struct {
    uint32_t width, height;      /* taille de l'image enregistrée */
    uint32_t frames;             /* nombre d'images */
    uint32_t fps_num, fps_den;   /* images par seconde = fps_num / fps_den */
    uint32_t iso;
    uint32_t shutter_us;         /* temps de pose, en microsecondes */
    uint32_t kelvin;             /* balance des blancs du boîtier, 0 si inconnue */
    uint32_t bits_per_pixel;
    uint32_t compressed;         /* 1 : compression sans perte */
    uint32_t focus_pixels;       /* 1 : photosites de mise au point corrigés */
    char camera[64];
    char lens[64];
} CinemMlvInfo;

/* look : 0 = Log (ARRI LogC3), 1 = Rec.709. Rend NULL en cas d'échec, raison dans err. */
CinemMlv *cinem_mlv_open(const char *path, int look, char *err, size_t err_len);
void cinem_mlv_close(CinemMlv *h);
int cinem_mlv_info(const CinemMlv *h, CinemMlvInfo *out);
int cinem_mlv_set_look(CinemMlv *h, int look, float exposure);

/* Son de la prise : PCM entier petit-boutiste, voies entrelacées. */
typedef struct {
    uint32_t channels;
    uint32_t sample_rate;        /* échantillons par seconde */
    uint32_t bits_per_sample;
    uint64_t bytes;              /* taille totale du son */
} CinemMlvAudio;

/* Rend 0 et remplit out si la prise a du son, 1 si elle n'en a pas. */
int cinem_mlv_audio_info(const CinemMlv *h, CinemMlvAudio *out);
/* Copie tout le son dans out (au moins `bytes` octets). Rend 0 si tout va bien. */
int cinem_mlv_audio_read(const CinemMlv *h, uint8_t *out, size_t len);

/* Rend une image en BGRA 8 bits. half != 0 : demi-taille (width/2 x height/2), rapide.
 * Peut être appelée depuis plusieurs fils à la fois. Rend 0 si tout va bien. */
int cinem_mlv_render(const CinemMlv *h, uint32_t frame, int half,
                     uint8_t *out, size_t stride, size_t len);

#ifdef __cplusplus
}
#endif
#endif

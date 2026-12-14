# Formato BitMusic (`.bitmusic`), versión 2

Una canción para el sintetizador de BitMotor. La guarda BitMusic, que también importará y exportará otros
formatos, y la reproduce `Music::Play("cancion.bitmusic")`. BitMotor la lee y la escribe con `Song::Load`,
`Song::Parse` y `Song::Save` (`include/BitMotor/Audio/Music.h`).

El código que la hace sonar está en `src/Audio/Song.cpp` y `src/Audio/Effects.h`. Este documento y esos
ficheros tienen que decir lo mismo.

La versión 2 añade a los instrumentos un filtro resonante, unísono, vibrato, glide, muestras y envíos a
efectos; a la canción, swing, humanización, reverb y delay; y a las notas, acordes y efectos por fila. Todo
lo nuevo está apagado por defecto, así que una canción de la versión 1 suena exactamente igual.

## Fichero

Es JSON en UTF-8. Las claves van en PascalCase, como el resto de datos de BitMotor. Una clave que falta
toma su valor por defecto, y una clave desconocida se avisa en el log.

```json
{
  "Format": "bitmusic", "Version": 2, "Bpm": 120, "Rows": 4, "Beats": 4, "Volume": 0.8, "Loop": 0,
  "Swing": 0.2, "Reverb": {"Size": 0.7}, "Delay": {"Rows": 3, "Feedback": 0.4},
  "Instruments": {
    "bass": {"Wave": "triangle", "Volume": 0.6, "Attack": 0.005, "Decay": 0.2, "Sustain": 0.5, "Release": 0.1},
    "kick": {"Wave": "sine", "Decay": 0.15, "Sustain": 0, "Sweep": -24, "SweepTime": 0.08},
    "pad": {"Wave": "saw", "Voices": 4, "Detune": 18, "Spread": 0.8, "Cutoff": 900, "Reverb": 0.5}
  },
  "Patterns": {
    "intro": {"Length": 16, "Tracks": [
      {"Instrument": "bass", "Notes": ["C2", "", "", "", "G1", "", "off"]},
      {"Instrument": "pad", "Notes": ["C4+E4+G4:0.7 cut>1@16"]}
    ]}
  },
  "Order": ["intro", "intro"]
}
```

### Canción

| Clave | Tipo | Por defecto | Significado |
|---|---|---|---|
| `Format` | texto | `"bitmusic"` | Tiene que ser `"bitmusic"`; si no, el fichero no se carga |
| `Version` | entero | 2 | Versión del formato. Una mayor que 2 se carga con un aviso |
| `Bpm` | número | 120 | Pulsos por minuto. Tiene que ser mayor que 0 |
| `Rows` | entero | 4 | Filas por pulso (4: cada fila es una semicorchea en 4/4). Tiene que ser mayor que 0 |
| `Beats` | entero | 4 | Pulsos por compás (4 en 4/4, 3 en 3/4). No cambia cómo suena: es para los editores y para exportar a otros formatos. Uno de 0 o menos se avisa |
| `Volume` | número | 1 | Multiplica toda la canción |
| `Loop` | entero | 0 | Posición de `Order` a la que vuelve al acabar. -1: la canción se para |
| `Instruments` | objeto | `{}` | Instrumentos por nombre |
| `Patterns` | objeto | `{}` | Patrones por nombre |
| `Order` | lista de textos | `[]` | Nombres de patrones en el orden en que suenan; se pueden repetir |
| `Swing` | 0..0.75 | 0 | Las filas impares de cada patrón empiezan esta parte de una fila tarde (0.33: aire de tresillo) |
| `HumanizeTime` | segundos, 0..0.05 | 0 | Cada fila de cada canal empieza hasta este tiempo tarde, siempre lo mismo |
| `HumanizeVolume` | 0..1 | 0 | Cada nota suena hasta esta parte más flojo, siempre lo mismo |
| `Reverb` | objeto | | La reverb de la canción (abajo) |
| `Delay` | objeto | | El eco de la canción (abajo) |

### Reverb y Delay

Suenan solo si algún instrumento les envía algo (`Reverb` o `Delay` del instrumento mayor que 0) y su
`Volume` es mayor que 0.

| Clave de `Reverb` | Tipo | Por defecto | Significado |
|---|---|---|---|
| `Size` | 0..1 | 0.6 | Tamaño de la sala: cuánto dura |
| `Damping` | 0..1 | 0.5 | Cuánto antes se apagan los agudos |
| `Width` | 0..1 | 1 | Anchura estéreo |
| `Volume` | número | 1 | Volumen de la reverb |

| Clave de `Delay` | Tipo | Por defecto | Significado |
|---|---|---|---|
| `Rows` | filas, 0..64 | 3 | Tiempo entre ecos, en filas: sigue el tempo |
| `Feedback` | 0..0.95 | 0.35 | Parte de cada eco que vuelve |
| `Damping` | 0..1 | 0.3 | Cuánto más oscuro es cada eco |
| `Volume` | número | 1 | Volumen de los ecos |
| `PingPong` | sí/no | `true` | Los ecos rebotan de izquierda a derecha |

### Instrumento

| Clave | Tipo | Por defecto | Significado |
|---|---|---|---|
| `Wave` | texto | `"square"` | `"sine"`, `"square"`, `"saw"`, `"triangle"`, `"noise"` o `"sample"`. Una desconocida suena como `"square"` |
| `Volume` | número | 0.5 | Volumen de sus notas |
| `Width` | número | 0.5 | Parte del ciclo en alto de `"square"` (0.5, 0.25, 0.125) |
| `Attack` | segundos | 0.005 | Subida de 0 a 1 |
| `Decay` | segundos | 0.1 | Bajada de 1 a `Sustain` |
| `Sustain` | 0..1 | 0.7 | Nivel que se mantiene mientras la nota sigue |
| `Release` | segundos | 0.1 | Bajada hasta 0 después de `"off"` |
| `LowPass` | 0..1 | 1 | Filtro paso bajo de un polo: 1 apagado, más pequeño es más oscuro |
| `Crush` | entero | 0 | Niveles por lado de la reducción de bits (0 apagado, 8 crujiente) |
| `Downsample` | entero | 1 | Muestras que se mantiene cada valor (1 apagado) |
| `Pan` | -1..1 | 0 | -1 izquierda, 1 derecha |
| `Sweep` | semitonos | 0 | Desliza el tono desde el inicio de la nota (un bombo: -24) |
| `SweepTime` | segundos | 0.1 | Tiempo que tarda el `Sweep` |
| `Transpose` | semitonos | 0 | Se suma a cada nota |
| `Cutoff` | Hz | 0 | Frecuencia de corte del filtro resonante (0 apagado) |
| `Resonance` | 0..1 | 0 | Resonancia del filtro: cuánto resalta la frecuencia de corte |
| `FilterEnv` | octavas | 0 | Cuánto abre la envolvente el filtro (a envolvente 1, el corte sube estas octavas) |
| `Filter` | texto | `"lowpass"` | `"lowpass"`, `"highpass"` o `"bandpass"`. Uno desconocido es `"lowpass"` |
| `Voices` | entero, 1..8 | 1 | Osciladores por nota (unísono). No cambia `"noise"` ni `"sample"` |
| `Detune` | cents | 0 | Separación de tono entre la primera y la última voz |
| `Spread` | 0..1 | 0 | Cuánto se reparten las voces en el estéreo |
| `Vibrato` | semitonos | 0 | Profundidad del vibrato |
| `VibratoRate` | Hz | 5 | Velocidad del vibrato |
| `VibratoDelay` | segundos | 0 | Tiempo que tarda el vibrato en llegar a toda su profundidad |
| `Glide` | segundos | 0 | Una nota nueva desliza desde el tono de la que sonaba (portamento) |
| `Reverb` | 0..1 | 0 | Cuánto se envía a la reverb de la canción |
| `Delay` | 0..1 | 0 | Cuánto se envía al eco de la canción |
| `Sample` | texto | `""` | Para `"sample"`: un WAV, FLAC, MP3 u OGG, relativo a la carpeta de la canción |
| `SampleNote` | nota MIDI | 60 | La nota a la que se grabó la muestra |
| `SampleLoop` | sí/no | `false` | La muestra se repite mientras dura la nota |

### Patrón y pista

| Clave | Tipo | Por defecto | Significado |
|---|---|---|---|
| `Length` | entero | 16 | Filas del patrón. Uno de 0 filas se salta |
| `Tracks` | lista | `[]` | Pistas. La pista N de cada patrón es el canal N de la canción |
| `Instrument` | texto | `""` | Nombre del instrumento de la pista. Si no existe, sus notas no suenan |
| `Notes` | lista de textos | `[]` | Una entrada por fila. Si faltan entradas, esas filas se tratan como `""`; si sobran, se ignoran |

Cada entrada de `Notes` tiene primero sus notas y después, separados por espacios, sus efectos de fila:

- **Una nota:** empieza una nota en el canal y corta lo que sonaba. Puede ser una letra (`A`-`G`, también
  en minúscula), un `#` o `b` opcional y la octava de -1 a 9: `"C4"` = 60, `"A4"` = 69 (440 Hz),
  `"F#3"`, `"Bb2"`. También puede ser el número MIDI directamente (`"60"`, `"61.5"`; de 0 a 127).
- **Un acorde:** hasta 8 notas unidas con `+` (`"C4+E4+G4"`). Empiezan a la vez, con una sola envolvente.
- **`":volumen"` detrás de las notas:** fija el volumen de esa nota o acorde (`"C4:0.5"`, `"C4+E4:0.5"`).
  Sin él, el volumen es 1.
- **`"off"`:** suelta la nota, que entra en su `Release`.
- **`""`, `"---"` o `"."`:** sigue lo que estaba sonando. Puede no estar si solo hay efectos (`"vol>0"`).
- **Efectos de fila**, cada uno `nombre=valor` (cambia al empezar la fila) o `nombre>valor` (va hasta ese
  valor en línea recta durante la fila), con `@filas` detrás de una rampa para que dure esas filas
  (`"vol>0@16"`). Cambian controles del canal, que siguen así para las notas siguientes hasta que otro
  efecto los cambie, y empiezan en su valor inicial cuando empieza la canción:
  - `vol`: multiplica el volumen del canal (empieza en 1).
  - `pan`: se suma al `Pan` del instrumento (empieza en 0).
  - `cut`: octavas que se suman al `Cutoff` del instrumento (empieza en 0; solo con `Cutoff` mayor que 0).
  - `bend`: semitonos que se suman a las notas (empieza en 0).

Una entrada que no es ninguna de estas se avisa al cargar y suena como `""`.

## Cómo suena

El sintetizador trabaja a 48000 muestras por segundo, en estéreo. Lo que sigue es exactamente lo que hace,
para que BitMusic y cualquier otra herramienta suenen igual.

**Tiempo.** Una fila dura `60 / (Bpm × Rows)` segundos, es decir `48000 × 60 / (Bpm × Rows)` muestras. Se
lleva la cuenta con decimales, así que el error no se acumula. La fila 0 del primer patrón suena en la
muestra 0. Al acabar un patrón se pasa al siguiente de `Order`. Al acabar `Order`, se vuelve a la posición
`Loop`. Si `Loop` es -1, o si la canción se reproduce sin repetir, cuando termina la última fila se sueltan
todas las notas y la canción termina cuando se apagan, y con ellas la reverb y los ecos. Los nombres de
`Order` que no existen se saltan.

**Swing y humanización.** La entrada de una fila (sus notas, su `"off"` y sus efectos) puede llegar tarde a
su canal: `Swing × muestras por fila` si la fila es impar dentro de su patrón, más `aleatorio₁ ×
HumanizeTime × 48000` si `HumanizeTime` es mayor que 0, sin pasar de una fila menos una muestra. Si el
retraso es menor que una muestra, la entrada suena en el momento; si no, espera ese número de muestras (si
llega otra entrada a ese canal antes, la que esperaba suena primero). Una nota humanizada suena con su
volumen por `1 − HumanizeVolume × aleatorio₂`. `aleatorio₁` y `aleatorio₂` (0..1) dependen solo de la
posición de `Order`, la fila, el canal y un número (1 o 2): `x = 0x9E3779B9 ^ (posición × 73856093) ^ (fila
× 19349663) ^ (canal × 83492791) ^ (número × 2654435761)` en 32 bits, tres pasos de xorshift32 (abajo), y
`(x & 0xFFFFFF) / 0x1000000`.

**Cada fila**, pista por pista: una nota o un acorde reinicia el canal con el instrumento de esa pista. Las
fases de cada nota pasan a la fase inicial de cada voz (0 con una voz), el tiempo de la nota a 0, la
posición de la muestra a 0, y los filtros y la reducción de bits se vacían. Si el instrumento nuevo tiene
`Glide` y el canal sonaba, el tono empieza en el de la primera nota que sonaba (con lo que le quedara de su
propio glide) y llega a la nota nueva en `Glide` segundos. `"off"` empieza el release desde el nivel actual.
Después se aplican los efectos de la fila: `=` fija el control; `>` lo lleva en línea recta desde donde esté
hasta el valor en `filas × muestras por fila` muestras (si eso es menos de una muestra, lo fija).

**Cada muestra**, en cada canal, primero avanzan las rampas de sus controles; después, si suena, con `t` el
tiempo desde el inicio de la nota y `dt = 1/48000`:

1. **Envolvente.**
   - Mientras `t < Attack`, vale `t / Attack`.
   - Mientras `t < Attack + Decay`, vale `1 + (Sustain − 1) × (t − Attack) / Decay`.
   - Después vale `Sustain`.
   - En el release vale `nivel_al_soltar × max(0, 1 − r / Release)`, con `r` el tiempo desde el `"off"`. Al
     llegar a 0, el canal se calla.
2. **Tono**, para cada nota del acorde:
   - `nota = Nota + Transpose + Sweep × min(1, t / SweepTime) + bend + Vibrato × min(1, t / VibratoDelay) ×
     sin(2π × VibratoRate × t) + glide`, con `glide = desde × max(0, 1 − t / Glide)`. Con `VibratoDelay` 0,
     ese `min` vale 1.
   - `hz = 440 × 2^((nota − 69) / 12)`.
3. **Onda.** Se lee con la fase `p` (0..1) y después la fase avanza `hz × dt`, quitando la parte entera.
   - sine: `sin(2π p)`
   - square: `1` si `p < Width`, si no `−1`
   - saw: `2p − 1`
   - triangle: `1 − 4 |p − 0.5|`
   - noise (solo la primera nota del acorde): un valor aleatorio que cambia cada vez que una fase que avanza
     `16 × hz × dt` da la vuelta, y en la primera muestra de la nota. El generador es xorshift32 (`x ^= x <<
     13; x ^= x >> 17; x ^= x << 5`), da `(x & 0xFFFFFF) / 0x7FFFFF − 1`, y la semilla del canal `i` es
     `0x9E3779B9 + i × 7919`.
   - sample: la muestra (la media de sus dos lados) en la posición `q`, interpolando en línea recta con la
     siguiente; después `q` avanza `hz / hz(SampleNote)`. Pasado el final vale 0, o con `SampleLoop` vuelve
     al principio (y la siguiente de la última es la primera). Si el fichero no se pudo leer, vale 0.
   - **Unísono** (`Voices` > 1, ni noise ni sample): la voz `v` de `N`, con `k = v / (N − 1)`, suena a `hz ×
     2^(Detune × (k − 0.5) / 1200)`, empieza con la fase `v × 0.61803398875` sin la parte entera, y se
     multiplica por `1 / √N`. Con `Spread` > 0 las voces van a dos lados: la voz `v` suma a la izquierda
     `onda × min(1, 1 − s)` y a la derecha `onda × min(1, 1 + s)`, con `s = Spread × (2k − 1)`. Sin
     `Spread` todo es un solo lado.
   - Las notas del acorde se suman.
4. **Muestra:** `s = onda × envolvente × Volume del instrumento × volumen de la nota`, y por `max(0, vol)` si
   el control `vol` no es 1. Con `Spread`, lo que sigue se hace a cada lado por separado, cada uno con sus
   filtros.
5. **Filtro resonante** (si `Cutoff > 0`): con `fc = Cutoff × 2^(FilterEnv × envolvente + cut)` limitada a
   20 Hz .. 21600 Hz, `g = tan(π × fc / 48000)`, `k = 2 × (1 − 0.97 × Resonance)`, `a1 = 1 / (1 + g × (g +
   k))`, `a2 = g × a1`, `a3 = g × a2`: `v3 = s − ic2`, `v1 = a1 × ic1 + a2 × v3`, `v2 = ic2 + a2 × ic1 + a3 ×
   v3`, `ic1 = 2 v1 − ic1`, `ic2 = 2 v2 − ic2`, y `s` es `v2` (lowpass), `s − k × v1 − v2` (highpass) o `v1`
   (bandpass).
6. **Filtro** (si `LowPass < 1`): `y += (s − y) × LowPass`, y `s = y`.
7. **Reducción de bits** (si `Crush > 0` o `Downsample > 1`): en las muestras `Downsample`, `2 × Downsample`...
   de la nota (contando desde 1) se guarda un valor nuevo, `round(s × Crush) / Crush` (o `s` si `Crush` es
   0), y la salida repite el último guardado (0 antes del primero).
8. **Panorama:** con `pan = Pan + pan del control` limitado a -1..1, a la izquierda `s × min(1, 1 − pan)`, a
   la derecha `s × min(1, 1 + pan)` (con `Spread`, cada lado el suyo).
9. **Envíos:** la izquierda y la derecha por `Reverb` van a la entrada de la reverb, y por `Delay` a la del
   eco. Un canal silenciado (`Music::Mute`, o `muted` en `Song::Render`) suena igual pero no suma ni envía
   nada.

Los canales se suman, se les suman la reverb y el eco, y todo se multiplica por `Volume` de la canción.
Después, el mezclador del juego aplica los volúmenes del jugador y suaviza lo que pasa de 0.8.

**Reverb** (la de Freeverb, de Jezar at Dreampoint). Cada lado tiene 8 filtros peine de `1116, 1188, 1277,
1356, 1422, 1491, 1557, 1617` muestras y 4 pasa-todo de `556, 441, 341, 225`; en la derecha, 23 más; todas
por `48000 / 44100` sin decimales. La entrada es `(izquierda + derecha) × 0.015` y entra en los 8 peines del
lado, que se suman y pasan por los 4 pasa-todo en orden. Un peine: `salida = buffer[i]`, `guardado = salida ×
(1 − d) + guardado × d`, `buffer[i] = entrada + guardado × f`, con `f = Size × 0.28 + 0.7` y `d = Damping ×
0.4`. Un pasa-todo: `b = buffer[i]`, `buffer[i] = entrada + b × 0.5`, `salida = b − entrada`. Con `w =
Width` y `m = 3 × Volume`, la izquierda suma `L × m × (w/2 + 0.5) + R × m × (1 − w)/2`, y la derecha igual
con los lados cambiados.

**Eco.** Dos líneas de `round(Rows × muestras por fila)` muestras (de 1 a 4 segundos). Se leen `l` y `r`
(lo escrito hace una vuelta), se oscurecen con `dl += (l − dl) × kd`, `dr += (r − dr) × kd`, con `kd = 1 −
0.9 × Damping`, y con `f = Feedback` se escribe: con `PingPong`, a la izquierda `(entrada izquierda +
derecha) / 2 + dr × f` y a la derecha `dl × f`; sin él, a cada lado su entrada más su `d × f`. La salida es
`l × Volume` y `r × Volume`.

**Final.** La canción acaba cuando, además de que no suene ninguna nota ni quede ninguna entrada esperando,
la reverb lleva más muestras que su peine más largo (y 64 más) con una salida por debajo de 10⁻⁶ y el eco más de una
vuelta escribiendo menos de 10⁻⁶.

## Para editores

Lo que usa BitMusic (y cualquier otra herramienta) para editar canciones sin leer el JSON ni copiar el
sintetizador (`include/BitMotor/Audio/Music.h`):

| Función | Para qué |
|---|---|
| `NoteEntry::Parse(texto)`, `NoteEntry::ToString()` | Leer y escribir una entrada de `Notes` igual que el sintetizador (`{On, 60, 0.5}` ↔ `"C4:0.5"`, con `Chord` y `Effects`) |
| `ParseNote(texto)`, `NoteName(nota)` | Nombre ↔ número MIDI (`"C#4"` ↔ 61, con sostenidos) |
| `song.Render(pasadas, silenciados)` | La canción como muestras (estéreo, 48000 Hz), sin el mezclador: exportar a WAV. Con `pasadas` > 1 repite desde `Loop`. `silenciados` (bit N, canal N) exporta pistas sueltas |
| `song.LoadSamples(carpeta)` | Leer las muestras de los instrumentos `"sample"` después de cambiarlos (`Song::Load` ya lo hace) |
| `Music::Play(song, fundido, repetir, orden, fila)` | Empezar en una posición de `Order` y una fila (el cursor del editor) |
| `Music::Position()` | La posición de `Order` y la fila que suenan (`Order` -1 si no suena una canción) |
| `Music::Mute(canal, sí/no)`, `Music::Muted(canal)` | Silenciar un canal (0..63) sin pararlo; sigue silenciado en las canciones siguientes |
| `Music::Level(canal)` | El pico de un canal en los últimos milisegundos: vúmetros |
| `Music::PlayNote(instrumento, nota, volumen, canción)`, `ReleaseNote(id)`, `ReleaseNotes()` | Tocar notas sueltas de un instrumento (hasta 16) encima de la música: probar instrumentos, tocar con el teclado. Sin reverb ni eco; un instrumento `"sample"` toma su fichero de `Samples` de la canción (sin canción suena callado) |

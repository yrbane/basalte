//! Bloc de départ d'un service (jalon 1.7, tâche 3) : ce qu'`init` dit à un
//! service au-delà de son mot de départ, sans registre de plus.
//!
//! Un fil créé par `thread_create` ne reçoit que `rdi` ([`crate::StartWord`]).
//! Le reste passe par une page qu'`init` écrit dans une `Memory` neuve, au
//! compte du service, et projette chez lui **en lecture seule** à
//! [`start_block_address`] ; `init` n'en garde aucune poignée. Le service la
//! relit avec [`StartBlock::read`], qui refuse tout bloc faux sans jamais
//! paniquer. C'est l'embryon du bloc de démarrage de l'étape 3 (capacités
//! nommées) : la version dit le format.
//!
//! Format (version [`START_VERSION`], petit-boutiste, [`START_BYTES`]
//! octets) : `BSLTSTRT`, version `u32`, longueur `u32`, puis la géométrie
//! du tampon d'écran (E4) : largeur, hauteur, pas (en pixels) et format
//! (0 : RGB, 1 : BGR), quatre `u32`, tous nuls pour un service qui ne
//! déclare pas `framebuffer` ou quand il n'y a pas de tampon.

/// Signature du bloc de départ.
pub const START_MAGIC: [u8; 8] = *b"BSLTSTRT";
/// Version du format.
pub const START_VERSION: u32 = 1;
/// Taille du bloc.
pub const START_BYTES: usize = 32;

const PAGE: u64 = 4096;
/// Pages de la pile d'un service (`basalte_uspace::INIT_STACK_PAGES`).
const STACK_PAGES: u64 = 64;
/// Plus grand format de pixel connu (0 : RGB, 1 : BGR).
const MAX_FORMAT: u32 = 1;

/// Adresse du bloc de départ d'un service dont le tampon de messages est
/// à `messages` (`basalte_uspace::InitLayout`) : au-dessus de la pile, une
/// page de garde entre les deux.
pub const fn start_block_address(messages: u64) -> u64 {
    messages + (2 + STACK_PAGES + 1) * PAGE
}

/// Géométrie d'un tampon d'écran de 32 bits par pixel (E4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub width: u32,
    pub height: u32,
    /// Pixels par ligne en mémoire, au moins `width`.
    pub stride: u32,
    /// 0 : RGB, 1 : BGR.
    pub format: u32,
}

impl Geometry {
    /// Lue dans les registres de départ d'`init` : `size` = largeur |
    /// hauteur << 32 (`rdx`), `layout` = pas | format << 32 (`r8`).
    pub const fn from_registers(size: u64, layout: u64) -> Self {
        Self {
            width: size as u32,
            height: (size >> 32) as u32,
            stride: layout as u32,
            format: (layout >> 32) as u32,
        }
    }

    /// Les deux registres de [`Self::from_registers`].
    pub const fn registers(&self) -> (u64, u64) {
        (
            self.width as u64 | (self.height as u64) << 32,
            self.stride as u64 | (self.format as u64) << 32,
        )
    }

    /// Octets qu'elle occupe (`pas × hauteur × 4`) ; `None` si elle est
    /// incohérente (dimension nulle, pas sous la largeur, format inconnu)
    /// ou trop grande pour se calculer.
    pub fn bytes(&self) -> Option<u64> {
        if self.width == 0
            || self.height == 0
            || self.stride < self.width
            || self.format > MAX_FORMAT
        {
            return None;
        }
        (u64::from(self.stride) * u64::from(self.height)).checked_mul(4)
    }

    /// Cohérente, et tout entière dans un tampon de `buffer` octets.
    pub fn valid(&self, buffer: u64) -> bool {
        self.bytes().is_some_and(|need| need <= buffer)
    }
}

/// Pourquoi un bloc de départ est refusé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartError {
    Truncated,
    BadMagic,
    BadVersion,
    BadLength,
    BadGeometry,
}

/// Bloc de départ d'un service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartBlock {
    /// Géométrie du tampon d'écran que le service reçoit, s'il en reçoit
    /// un.
    pub framebuffer: Option<Geometry>,
}

impl StartBlock {
    /// Écrit le bloc au début de `out` ; rend sa taille. `None` si `out`
    /// est trop court ou la géométrie incohérente (rien n'est alors
    /// écrit).
    pub fn write(&self, out: &mut [u8]) -> Option<usize> {
        let g = match self.framebuffer {
            Some(g) => {
                g.bytes()?;
                [g.width, g.height, g.stride, g.format]
            }
            None => [0; 4],
        };
        let out = out.get_mut(..START_BYTES)?;
        out[..8].copy_from_slice(&START_MAGIC);
        out[8..12].copy_from_slice(&START_VERSION.to_le_bytes());
        out[12..16].copy_from_slice(&(START_BYTES as u32).to_le_bytes());
        for (i, v) in g.iter().enumerate() {
            out[16 + 4 * i..20 + 4 * i].copy_from_slice(&v.to_le_bytes());
        }
        Some(START_BYTES)
    }

    /// Lit et valide le bloc au début de `bytes`.
    pub fn read(bytes: &[u8]) -> Result<Self, StartError> {
        let b = bytes.get(..START_BYTES).ok_or(StartError::Truncated)?;
        let word = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        if b[..8] != START_MAGIC {
            return Err(StartError::BadMagic);
        }
        if word(8) != START_VERSION {
            return Err(StartError::BadVersion);
        }
        if word(12) != START_BYTES as u32 {
            return Err(StartError::BadLength);
        }
        let g = Geometry {
            width: word(16),
            height: word(20),
            stride: word(24),
            format: word(28),
        };
        if b[16..32].iter().all(|v| *v == 0) {
            return Ok(Self { framebuffer: None });
        }
        if g.bytes().is_none() {
            return Err(StartError::BadGeometry);
        }
        Ok(Self {
            framebuffer: Some(g),
        })
    }
}

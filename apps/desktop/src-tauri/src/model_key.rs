use base64::{engine::general_purpose::STANDARD, Engine};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};
use zeroize::{Zeroize, Zeroizing};

fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, ()> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| ())?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

enum Operation {
    Protect,
    Unprotect,
}

fn transform(operation: Operation, input: &[u8], binding: &[u8]) -> Result<Zeroizing<Vec<u8>>, ()> {
    let input = blob(input)?;
    let entropy = blob(binding)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // DPAPI only reads the input slices during the call. Windows owns the output
    // allocation until we copy it, wipe it and release it with LocalFree.
    unsafe {
        let ok = match operation {
            Operation::Protect => CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            ),
            Operation::Unprotect => CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            ),
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(());
        }
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

pub fn protect(key: &str, binding: &[u8]) -> Result<String, String> {
    transform(Operation::Protect, key.as_bytes(), binding)
        .map(|bytes| STANDARD.encode(&*bytes))
        .map_err(|_| {
            "Windows не удалось зашифровать ключ API. Попробуйте сохранить его ещё раз.".into()
        })
}

pub fn unprotect(ciphertext: &str, binding: &[u8]) -> Result<Zeroizing<String>, String> {
    let error =
        "Не удалось прочитать сохранённый ключ API. Введите его заново в настройках модели.";
    let encrypted = STANDARD.decode(ciphertext).map_err(|_| error)?;
    let bytes = transform(Operation::Unprotect, &encrypted, binding).map_err(|_| error)?;
    Ok(Zeroizing::new(
        std::str::from_utf8(&bytes).map_err(|_| error)?.to_owned(),
    ))
}

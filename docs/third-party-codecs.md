# Dependencias de códec

Se utiliza `openh264` 0.9.10 y su dependencia `openh264-sys2`, fijadas por Cargo.lock. El wrapper y el código de OpenH264 están identificados por su distribución como BSD-2-Clause. No se copia código de RustDesk ni se utiliza un ejecutable FFmpeg en el producto.

La biblioteca se compila desde fuentes en este proyecto. No se debe asumir que este build está cubierto por la licencia de patentes de los binarios distribuidos por Cisco. Las licencias de código y las patentes H.264 son cuestiones distintas; revisar las condiciones aplicables antes de distribuir binarios. La integración actual no resuelve firma, instalador ni obligaciones de distribución de terceros.

Referencias: [crate openh264](https://crates.io/crates/openh264), [OpenH264 de Cisco](https://github.com/cisco/openh264).

El encoder opcional `h264-hw` usa las APIs Media Foundation de Windows y el driver instalado; no instala SDKs de GPU ni descarga encoders. Se enumera solo hardware registrado. OpenH264 sigue siendo el decoder. La disponibilidad del driver y las condiciones de distribución del sistema no sustituyen la revisión de las obligaciones del producto.

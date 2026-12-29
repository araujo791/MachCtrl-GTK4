# MachCtrl

Monitor e Otimizador de Hardware para Linux — versão nativa com **Rust + Tauri v2 + React**.

Visual dark/light moderno, backend Rust lendo os sensores direto de `/proc` e `/sys`
(sem `sysinfo`, sem Electron, sem WebView pesado — usa o WebKitGTK do próprio sistema).

## Telas

- **Visão Geral** — cards de CPU/Memória/GPU com gráficos ao vivo, Top Processos (RAM) e Rede
- **CPU** — multi-socket (um card por CPU física), grid de núcleos com atividade + temperatura
- **Memória** — uso, módulos e posições vazias informadas pela BIOS (SMBIOS)
- **Discos** — todas as partições com barra de uso
- **Fans** — RPM e PWM com modos Automático, Máximo e Curva
- **Energia** — perfis Economia / Equilibrado / Desempenho
- **Limpeza** — tarefas de limpeza do sistema
- **Ajuste** — otimizações do sistema *(em construção)*

## Dependências do sistema (CachyOS / Arch)

```bash
sudo pacman -S --needed rust nodejs npm webkit2gtk-4.1 base-devel \
  curl wget file openssl gtk3 libappindicator-gtk3 librsvg
```

## Rodar em modo desenvolvimento

```bash
npm install
npm run tauri dev
```

## Compilar o app final

```bash
npm install
npm run tauri build
```

O binário/pacote sai em `src-tauri/target/release/` (e `bundle/` para .deb/.rpm/AppImage).

## Abertura e permissões

No Arch Linux e derivados, instale o pacote `machctrl-bin` ou compile
o pacote `machctrl` deste repositório. A autorização do gerenciador de pacotes é necessária na
instalação. A interface abre com o usuário atual e consulta automaticamente
os slots pelo serviço ou pelo udev. O total reflete o firmware, que pode
listar mais posições que os conectores físicos da placa.

O serviço machctrld inicia com o sistema. Processos de usuários do grupo
wheel com sessão ativa no seat0 podem solicitar as operações implementadas
pelo serviço sem senha, inclusive limpeza de pacotes, controle de ventoinhas
e ajustes persistentes. A interface não deve ser executada como root.
Outros usuários podem monitorar com os dados disponíveis na própria sessão.

O executável avulso não instala o serviço. A disponibilidade dos controles
depende dos drivers, dos sensores e das interfaces expostas pelo kernel.

# MachCtrl no Arch Linux e derivados

O ramo `main` reúne o código, os arquivos de distribuição em `dist-aur/` e as duas receitas de empacotamento.

- `packaging/bin/PKGBUILD` instala o binário pré-compilado publicado no AUR como [machctrl-bin](https://aur.archlinux.org/packages/machctrl-bin).
- `packaging/PKGBUILD` compila o código-fonte desta versão. Para usá-lo, execute `makepkg -si` em `packaging/`.

As receitas usam URLs fixadas pelo identificador do commit que contém os arquivos e verificam o SHA-256. Assim, novas alterações no ramo não afetam instalações anteriores.

## Preparar uma atualização

1. Sincronize a versão na interface, nos manifestos e nos arquivos de dependências do npm e do Cargo.
2. Execute os testes e gere o binário com `./packaging/make-release.sh`. Monte também o arquivo de fontes com a pasta raiz `machctrl-<versão>/`, sem incluir dependências, diretórios de compilação ou arquivos de versões anteriores.
3. Publique os dois arquivos em `dist-aur/` e anote o identificador do commit.
4. Atualize a versão, a URL e a soma SHA-256 em cada receita. Verifique os downloads com `makepkg --verifysource` e teste a construção dos pacotes.
5. Para atualizar o AUR, copie `packaging/bin/PKGBUILD` e `packaging/bin/machctrl.install` para o repositório de `machctrl-bin`. Gere `.SRCINFO` com `makepkg --printsrcinfo > .SRCINFO` e revise os três arquivos antes do envio.

## Instalação

A interface abre com o usuário atual pelo lançador `/usr/bin/machctrl`. O script de instalação habilita o serviço `machctrld` e o reinicia em atualizações. Consulte as permissões no [README principal](../README.md).
